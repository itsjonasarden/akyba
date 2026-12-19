//! Settings → Devices: the person's iPhone, iPad and other Macs on one page. One button connects
//! this Mac; then come the Macs found to add, who asks to be let in, every device linked or
//! allowed, and how to add another. What it says is in `akyba_core::machines::devices`.

use akyba_core::machines::devices::{self, Ask, Asking, Connection, Device, Found, Kind, Page, State, Wait};
use akyba_core::machines::{Linked, Standing};
use akyba_design::{color, space, text};
use gpui_kit::{
    App, ClipboardItem, Context, IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};

use crate::chrome;
use crate::machines::Machines;
use crate::phone::{PhoneState, Pressed, Status};
use crate::settings::Settings;
use crate::settings::view::{Row, Section, SettingsView};
use crate::theme::{self, TypeScale as _, len};

impl SettingsView {
    pub fn devices(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        let stand_in = stand_in();
        let made_up = stand_in.is_some();
        let page = stand_in.unwrap_or_else(|| page(settings.phone, cx));
        let mut rows = vec![self.connection(&page.connection, cx)];
        rows.extend(page.left_behind.as_deref().map(left_behind));
        rows.extend(page.asking.iter().map(wants_to_connect));
        rows.extend(page.found.iter().map(found));
        rows.extend(page.devices.iter().enumerate().map(|(index, device)| your_device(index, device)));
        if page.can_add() {
            rows.push(self.add_a_phone(made_up, cx));
            rows.push(self.add_a_mac(page.another_mac(), cx));
            rows.push(link_from_a_mac());
        }
        if matches!(page.connection, Connection::On { .. }) {
            rows.push(self.quiet_at_the_mac(settings));
        }
        if let Connection::On { account: Some(account) } = &page.connection {
            rows.push(self.account(account));
        }
        rows
    }

    /// The one button that connects this Mac, then the switch and the account.
    fn connection(&self, connection: &Connection, cx: &mut Context<Self>) -> Row {
        let control = match connection {
            Connection::New | Connection::SignedOut => chrome::row_button("devices-connect", "Connect", true)
                .on_click(cx.listener(|this, _, _, cx| {
                    crate::phone::connect(cx);
                    this.change(cx, |settings| settings.phone = true);
                }))
                .into_any_element(),
            Connection::Connecting(Wait::SignOut) => div().into_any_element(),
            Connection::Connecting(wait) => {
                let cancel = chrome::row_button("devices-cancel", "Cancel", false)
                    .on_click(cx.listener(|this, _, _, cx| this.change(cx, |settings| settings.phone = false)));
                let again = (*wait == Wait::SignIn).then(|| {
                    chrome::row_button("devices-sign-in", "Open again", false).on_click(|_, _, cx| {
                        if let Some(url) = sign_in_page(cx) {
                            crate::phone::open_sign_in_page(&url, cx);
                        }
                    })
                });
                beside(again.into_iter().chain([cancel])).into_any_element()
            }
            Connection::WantsLogs => self.sign_out_button().into_any_element(),
            Connection::On { .. } | Connection::Off | Connection::Failed(_) => self
                .switch("devices-on", *connection != Connection::Off, |settings, on| settings.phone = on)
                .into_any_element(),
        };
        Row::new(Section::Devices, "Connect your devices", connection.words(), control)
    }

    /// iPhone or iPad: its QR code opens in the row, with the name to type for one that can't scan.
    fn add_a_phone(&self, made_up: bool, cx: &mut Context<Self>) -> Row {
        let open = self.code_open || (made_up && std::env::var_os("AKYBA_DEVICES_CODE").is_some());
        let button = chrome::row_button("devices-code", if open { "Hide code" } else { "Show code" }, false).on_click(
            cx.listener(|this, _, _, cx| {
                this.code_open = !this.code_open;
                cx.notify();
            }),
        );
        let row = Row::new(Section::Devices, "iPhone or iPad", "Scan a code with its camera.", button)
            .icon(Kind::Phone.icon())
            .under("Add another");
        // A code is made only while one shows: every section's rows are built for search, and a search
        // can leave the code open behind another section.
        let on_screen = self.is_shown(Section::Devices, cx);
        let shown = if !open || !on_screen {
            None
        } else if made_up {
            let host = "akyba-sam-s-macbook.example.ts.net";
            Some((akyba_core::phone::add::link(host, 7377, "Sam's MacBook", "ABCDEFGHIJKLMNOP"), host.to_owned()))
        } else {
            cx.try_global::<PhoneState>().and_then(|state| Some((state.add_link()?, crate::phone::host(cx)?)))
        };
        match shown.and_then(|(link, host)| Some((akyba_core::phone::add::Squares::of(&link)?, host))) {
            Some((squares, host)) => row.below(Some(code(squares, host).into_any_element())),
            None => row,
        }
    }

    /// Another Mac: this Mac's link, to paste there.
    fn add_a_mac(&self, how: &'static str, cx: &mut Context<Self>) -> Row {
        let copy = chrome::row_button("devices-copy", if self.link_copied { "Copied" } else { "Copy link" }, false)
            .on_click(cx.listener(|this, _, _, cx| {
                let Some(link) = cx.try_global::<PhoneState>().and_then(PhoneState::add_link) else { return };
                if !crate::spike::copied(&link) {
                    cx.write_to_clipboard(ClipboardItem::new_string(link));
                }
                this.link_copied = true;
                cx.notify();
            }));
        Row::new(Section::Devices, "Mac", how, copy).icon(Kind::Mac.icon()).under("Add another")
    }

    /// How long this Mac goes untouched before your phone hears of your agents again: while you use
    /// it, you see them here.
    fn quiet_at_the_mac(&self, settings: &Settings) -> Row {
        Row::new(
            Section::Devices,
            "Quiet while you're here",
            "Your phone isn't notified while you use this Mac, until it has gone untouched this long; locked or asleep, at once. Each agent notifies once until you look at it.",
            self.choice(
                "devices-quiet",
                &[("1 minute", 1), ("5 minutes", 5), ("15 minutes", 15), ("30 minutes", 30), ("Even while here", 0)],
                settings.phone_quiet_minutes,
                |settings, minutes| settings.phone_quiet_minutes = minutes,
            ),
        )
        .icon("moon")
        .under("Notifications")
    }

    /// The account, to sign out of, at the foot: seldom needed, and away from the switch.
    fn account(&self, account: &str) -> Row {
        let words = "Sign out to use another account on this Mac.";
        Row::new(Section::Devices, account.to_owned(), words, self.sign_out_button())
            .icon("user")
            .under("Tailscale account")
    }

    fn sign_out_button(&self) -> gpui_kit::Stateful<gpui_kit::Div> {
        let workspace = self.workspace();
        chrome::row_button("devices-sign-out", "Sign out", false).on_click(move |_, window, cx| {
            let workspace = workspace.clone();
            chrome::confirm(
                "Sign out of Tailscale?",
                devices::SIGN_OUT_COST,
                "Sign out",
                move |_, cx| {
                    crate::phone::sign_out(cx);
                    let _ = workspace
                        .update(cx, |workspace, cx| workspace.change_settings(|settings| settings.phone = false, cx));
                },
                window,
                cx,
            );
        })
    }
}

/// Signed out here, but Tailscale couldn't be told, so the person finishes it there.
fn left_behind(name: &str) -> Row {
    let open = chrome::row_button("devices-admin", "Open page", false)
        .on_click(|_, _, cx| cx.open_url("https://login.tailscale.com/admin/machines"));
    Row::new(Section::Devices, "Signed out on this Mac only", devices::left_behind(name), open).icon("triangle-alert")
}

/// The other way round: a link another Mac copied.
fn link_from_a_mac() -> Row {
    let paste =
        chrome::row_button("devices-paste", "Paste link", false).on_click(|_, window, cx| paste_link(window, cx));
    let words = "It lets this Mac in without pressing Allow there.";
    Row::new(Section::Devices, "A link from another Mac", words, paste).icon("link-2").under("Add another")
}

/// A row's two buttons, side by side.
fn beside(buttons: impl IntoIterator<Item = gpui_kit::Stateful<gpui_kit::Div>>) -> gpui_kit::Div {
    div().flex().gap(len(space::SPACE_2)).children(buttons)
}

/// What a Mac that isn't linked yet offers: Add, then while it waits for Allow there, Cancel.
fn adding(found: &Found) -> Vec<gpui_kit::Stateful<gpui_kit::Div>> {
    let id = |what: &str| SharedString::from(format!("devices-{what}-{}", found.host));
    match (&found.ask, found.key) {
        (Ask::Not, _) | (_, None) => {
            let linked =
                Linked { name: found.name.clone(), host: found.host.clone(), port: found.port, token: None, id: None };
            let add = chrome::row_button(id("add"), "Add", true)
                .on_click(move |_, _, cx| crate::machines::add(linked.clone(), None, cx));
            vec![add]
        }
        (ask, Some(key)) => {
            let cancel = chrome::row_button(id("cancel"), "Cancel", false)
                .on_click(move |_, _, cx| crate::machines::remove(key, cx));
            let again = (*ask == Ask::Refused).then(|| {
                chrome::row_button(id("again"), "Ask again", true)
                    .on_click(move |_, _, cx| crate::machines::ask_again(key, cx))
            });
            [cancel].into_iter().chain(again).collect()
        }
    }
}

/// A Mac that runs Akyba and isn't linked yet.
fn found(found: &Found) -> Row {
    Row::new(Section::Devices, found.name.clone(), found.words(), beside(adding(found)))
        .icon(Kind::Mac.icon())
        .under("Found on your account")
}

/// A device asking to be let in here.
fn wants_to_connect(asking: &Asking) -> Row {
    let client = asking.client;
    let id = |what: &str| SharedString::from(format!("devices-{what}-{client}"));
    let answer = move |allowed: bool| {
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| crate::phone::answer(client, allowed, cx)
    };
    let buttons = [
        chrome::row_button(id("refuse"), "Don't allow", false).on_click(answer(false)),
        chrome::row_button(id("allow"), "Allow", true).on_click(answer(true)),
    ];
    Row::new(Section::Devices, asking.name.clone(), asking.words(), beside(buttons))
        .icon(asking.kind.icon())
        .under("Wants to connect")
}

/// A device linked from here, allowed in here, or both; Remove asks first, saying what goes. A Mac
/// allowed in whose agents don't show here has Add before it, and while that waits, its buttons alone.
fn your_device(index: usize, device: &Device) -> Row {
    let removed = device.clone();
    let remove = chrome::row_button(SharedString::from(format!("devices-remove-{index}")), "Remove", false).on_click(
        move |_, window, cx| {
            let device = removed.clone();
            chrome::confirm(
                format!("Remove {}?", device.name),
                device.cost(),
                "Remove",
                move |_, cx| {
                    if let Some(key) = device.linked {
                        crate::machines::remove(key, cx);
                    }
                    for id in &device.allowed {
                        crate::phone::remove(id, cx);
                    }
                },
                window,
                cx,
            );
        },
    );
    let waits = device.found.as_ref().is_some_and(|found| found.ask != Ask::Not);
    let add = device.found.as_ref().map(adding).unwrap_or_default();
    let control = beside((!waits).then_some(remove).into_iter().chain(add));
    Row::new(Section::Devices, device.name.clone(), device.words(), control)
        .icon(device.kind.icon())
        .under("Your devices")
}

/// What the page shows now.
fn page(on: bool, cx: &App) -> Page {
    let state = cx.try_global::<PhoneState>();
    let now = crate::git::worktrees_view::now();
    let allowed: Vec<Device> = state
        .map(PhoneState::allowed)
        .unwrap_or_default()
        .into_iter()
        .map(|device| Device {
            kind: Kind::of(device.kind, &device.name),
            state: match device.last_here {
                _ if device.here => State::connected([]),
                Some(last) => State::LastHere(now - last),
                None => State::Allowed(now - device.paired_at),
            },
            name: device.name,
            linked: None,
            allowed: vec![device.id],
            machine: device.machine,
            host: device.host,
            found: None,
        })
        .collect();
    let machines = cx.try_global::<Machines>().map(|machines| machines.list.as_slice()).unwrap_or_default();
    // One that never let this Mac in is still being added, whatever its link is doing.
    let (linked, adding): (Vec<_>, Vec<_>) = machines.iter().partition(|machine| machine.saved.token.is_some());
    let linked: Vec<Device> = linked
        .into_iter()
        .map(|machine| Device {
            name: machine.saved.name.clone(),
            kind: Kind::Mac,
            state: match &machine.standing {
                Standing::Linked => State::connected(machine.panes.iter().map(akyba_core::phone::remote::Pane::state)),
                Standing::Away(why) => State::Away(why.clone()),
                Standing::Refused => State::Away("It no longer allows this Mac.".into()),
                Standing::Connecting | Standing::Asking => State::Connecting,
            },
            linked: Some(machine.key),
            allowed: Vec::new(),
            machine: machine.saved.id.clone(),
            host: None,
            found: None,
        })
        .collect();
    let connection = connection(on, state, !allowed.is_empty() || !machines.is_empty());
    let mut found: Vec<Found> = adding
        .into_iter()
        .map(|machine| Found {
            name: machine.saved.name.clone(),
            host: machine.saved.host.clone(),
            port: machine.saved.port,
            ask: match &machine.standing {
                Standing::Refused => Ask::Refused,
                Standing::Away(why) => Ask::Away(why.clone()),
                Standing::Connecting | Standing::Asking | Standing::Linked => Ask::Waiting,
            },
            key: Some(machine.key),
        })
        .collect();
    if matches!(connection, Connection::On { .. }) {
        found.extend(crate::machines::to_add(cx).into_iter().map(|(name, host)| Found {
            name,
            host,
            port: akyba_phone::DEFAULT_PORT,
            ask: Ask::Not,
            key: None,
        }));
    }
    let left_behind = state.and_then(|state| state.sign_in.left_behind.clone());
    let asking = crate::phone::asking(cx).map(|asking| Asking {
        client: asking.client,
        kind: Kind::of(asking.kind, &asking.name),
        name: asking.name,
        ago: now - asking.at,
    });
    let devices = devices::merge(linked, allowed, &mut found);
    Page { connection, found, asking: asking.into_iter().collect(), devices, left_behind }
}

/// Where this Mac stands; `known` when it has devices, so it was connected before.
fn connection(on: bool, state: Option<&PhoneState>, known: bool) -> Connection {
    use akyba_tailscale::State as Node;
    let Some(state) = state else { return if known { Connection::Off } else { Connection::New } };
    let sign_in = &state.sign_in;
    let known = known || sign_in.before;
    if sign_in.signing_out {
        return Connection::Connecting(Wait::SignOut);
    }
    if !on {
        return if known { Connection::Off } else { Connection::New };
    }
    if let Some(why) = &sign_in.problem {
        return Connection::Failed(why.clone());
    }
    match (&state.status, &state.tailscale) {
        (Status::Unreachable(why), _) => Connection::Failed(why.clone()),
        (_, Node::Stopped | Node::Starting | Node::NeedsLogin { url: None }) => {
            Connection::Connecting(if sign_in.is_slow() { Wait::Slow } else { Wait::Start })
        }
        // Switched on with nobody signed in, as Akyba started: nobody asked for a browser yet.
        (_, Node::NeedsLogin { url: Some(_) }) if sign_in.pressed == Pressed::No => {
            if known {
                Connection::SignedOut
            } else {
                Connection::New
            }
        }
        (_, Node::NeedsLogin { url: Some(_) }) => Connection::Connecting(Wait::SignIn),
        (_, Node::WantsLogs) => Connection::WantsLogs,
        (_, Node::NeedsApproval) => Connection::Connecting(Wait::Approval),
        (_, Node::Running { account, .. }) => Connection::On { account: account.clone() },
    }
}

fn sign_in_page(cx: &App) -> Option<String> {
    match &cx.try_global::<PhoneState>()?.tailscale {
        akyba_tailscale::State::NeedsLogin { url } => url.clone(),
        _ => None,
    }
}

/// The QR code a phone scans to add this Mac, and beside it, centred on it, the name to type.
fn code(squares: akyba_core::phone::add::Squares, host: String) -> impl IntoElement {
    let muted =
        |words: &'static str| div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(words);
    div().flex().items_center().gap(len(space::SPACE_5)).child(qr_code(squares)).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(muted("It works once, for ten minutes."))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_0))
                    .child(muted("Or type this name in Akyba there:"))
                    .child(
                        // It has no spaces, so it breaks anywhere; it can be selected and copied.
                        gpui_kit::component::text::TextView::markdown("devices-host", host)
                            .selectable(true)
                            .w_full()
                            .text_scale(text::BODY),
                    ),
            ),
    )
}

/// How wide the QR code is drawn, its quiet zone included.
const QR_SIZE: f32 = 160.;
/// The light margin a QR code needs around it, in squares.
const QR_QUIET: usize = 4;

/// A QR code drawn square by square: near-black on a white tile, its quiet zone included, in both
/// appearances, since some scanners miss a code drawn light on dark.
fn qr_code(squares: akyba_core::phone::add::Squares) -> impl IntoElement {
    #[expect(clippy::cast_precision_loss, reason = "a QR code is at most 177 squares across")]
    let square = QR_SIZE / (squares.width + 2 * QR_QUIET) as f32;
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, (), window: &mut Window, _: &mut App| {
            window.paint_quad(gpui_kit::fill(bounds, theme::color(color::INK_ON_ACCENT)));
            let ink = theme::color(color::INK_ON_SIGNAL);
            for y in 0..squares.width {
                for x in 0..squares.width {
                    if squares.is_dark(x, y) {
                        #[expect(clippy::cast_precision_loss, reason = "a QR code is at most 177 squares across")]
                        let at = gpui_kit::point(
                            bounds.origin.x + px((x + QR_QUIET) as f32 * square),
                            bounds.origin.y + px((y + QR_QUIET) as f32 * square),
                        );
                        // A hair wider, so neighbouring squares meet without seams.
                        let side = px(square + 0.5);
                        window.paint_quad(gpui_kit::fill(gpui_kit::Bounds::new(at, gpui_kit::size(side, side)), ink));
                    }
                }
            }
        },
    )
    .flex_none()
    .size(px(QR_SIZE))
}

/// Asks for the link another Mac's Settings → Devices copies, and links to that Mac.
fn paste_link(window: &mut Window, cx: &mut App) {
    crate::editor::files_view::ask_name(
        "Add a Mac",
        "Press Copy link in Settings → Devices on the other Mac, and paste it here. It lets this Mac in without anyone pressing Allow there."
            .to_owned(),
        String::new(),
        "Add",
        window,
        cx,
        |link, _, cx| crate::machines::add_from_link(&link, cx),
    );
}

/// A spike draws the page at one of its moments, made up, reaching nothing
/// (`AKYBA_FAKE_DEVICES=connected`, or any of the others here).
fn stand_in() -> Option<Page> {
    let moment = std::env::var("AKYBA_FAKE_DEVICES").ok()?;
    let signed_in = Connection::On { account: Some("sam@example.com".into()) };
    let empty =
        Page { connection: signed_in, left_behind: None, found: Vec::new(), asking: Vec::new(), devices: Vec::new() };
    let studio = |ask: Ask| Found {
        name: "Studio".into(),
        host: "akyba-studio.example.ts.net".into(),
        port: 7377,
        key: (ask != Ask::Not).then_some(0),
        ask,
    };
    let device = |name: &str, kind: Kind, state: State| Device {
        name: name.into(),
        kind,
        state,
        linked: (kind == Kind::Mac).then_some(0),
        allowed: vec![name.into()],
        machine: None,
        host: None,
        found: None,
    };
    let allowed_in = |ask: Ask| Device {
        linked: None,
        found: Some(studio(ask)),
        ..device("Studio", Kind::Mac, State::Connected { working: 0, need_you: 0 })
    };
    Some(match moment.as_str() {
        "new" => Page { connection: Connection::New, ..empty },
        "slow" => Page { connection: Connection::Connecting(Wait::Slow), ..empty },
        "signed-out" => Page { connection: Connection::SignedOut, ..empty },
        "off" => Page {
            connection: Connection::Off,
            devices: vec![device("Sam's iPhone", Kind::Phone, State::LastHere(86_400))],
            ..empty
        },
        "failed" => Page {
            connection: Connection::Failed("another app, maybe another Akyba, uses port 7377 on this Mac".into()),
            ..empty
        },
        "refused" => Page { found: vec![studio(Ask::Refused)], ..empty },
        "connecting" => Page { connection: Connection::Connecting(Wait::SignIn), ..empty },
        "left-behind" => Page { connection: Connection::New, left_behind: Some("akyba-sam-s-macbook".into()), ..empty },
        "found" => Page { found: vec![studio(Ask::Not)], ..empty },
        "allowed" => Page { devices: vec![allowed_in(Ask::Not)], ..empty },
        "allowed-adding" => Page { devices: vec![allowed_in(Ask::Waiting)], ..empty },
        "wants-logs" => Page { connection: Connection::WantsLogs, ..empty },
        "adding" => Page { found: vec![studio(Ask::Waiting)], ..empty },
        _ => Page {
            asking: vec![Asking { client: 0, name: "Sam's iPad".into(), kind: Kind::Tablet, ago: 5 }],
            devices: vec![
                device("Studio", Kind::Mac, State::Connected { working: 3, need_you: 0 }),
                device("Sam's iPhone", Kind::Phone, State::LastHere(120)),
            ],
            ..empty
        },
    })
}
