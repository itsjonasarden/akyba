//! The Phone feature in the app: the server phones reach Akyba through. For now it starts only
//! with `AKYBA_PHONE=1` and prints the address to open; Settings → Phone comes with pairing.

use gpui_kit::{App, Global};

/// The phone's web app, built into Akyba so the two never disagree about the protocol.
const PAGE: &str = include_str!("../../../web/index.html");

/// The running server, kept for as long as Akyba runs.
struct Phone {
    _server: akyba_phone::Server,
}

impl Global for Phone {}

/// Starts the server on the Mac's Tailscale address, when asked to.
pub fn start(cx: &mut App) {
    if std::env::var_os("AKYBA_PHONE").is_none() {
        return;
    }
    match akyba_phone::Server::on_tailscale(akyba_phone::DEFAULT_PORT, PAGE) {
        Ok((server, events)) => {
            eprintln!("Phone: open {} on your phone", akyba_phone::url(server.address()));
            cx.set_global(Phone { _server: server });
            cx.spawn(async move |_| {
                while let Ok(event) = events.recv().await {
                    eprintln!("Phone: {event:?}");
                }
            })
            .detach();
        }
        Err(error) => eprintln!("Phone: not started: {error}"),
    }
}
