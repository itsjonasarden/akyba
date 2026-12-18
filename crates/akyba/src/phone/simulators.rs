//! The iOS simulators booted on the Mac, for a phone: their list, and a booted one's screen as
//! JPEG frames, read from the simulator itself with `simctl` (never the Mac's screen) while a
//! phone watches. Touching them back goes through Akyba's simulator helper (see `simulator`).

use std::rc::Rc;
use std::time::{Duration, Instant};

use akyba_core::phone::protocol::{self, ToPhone};
use akyba_core::phone::simulators;
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _, Task};

use crate::machines::simulator::{list, run};

/// The fastest frames go: one every this long at most.
const FRAME_EVERY: Duration = Duration::from_millis(66);

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

/// Sends the booted simulators, read off the main thread.
pub fn simulators(server: Rc<Server>, client: ClientId, cx: &mut App) {
    let read = cx.background_spawn(async { (list(), crate::machines::simulator::helper_path().is_some()) });
    cx.spawn(async move |cx| {
        let (mut simulators, control) = read.await;
        let panes = cx.update(|cx| crate::phone::simulator_panes(cx));
        for simulator in &mut simulators {
            simulator.pane = panes.get(&simulator.udid).cloned();
        }
        send(&server, client, &ToPhone::Simulators { simulators, control });
    })
    .detach();
}

/// One frame of a simulator's screen as JPEG, shrunk to `width` when it's wider, and the
/// full-size frame to compare the next one with. Blocks.
fn frame(udid: &str, width: Option<u32>, scratch: &std::path::Path) -> Option<(Vec<u8>, Vec<u8>)> {
    let full = scratch.join("frame.jpg");
    let path = full.to_str()?;
    run("/usr/bin/xcrun", &["simctl", "io", udid, "screenshot", "--type=jpeg", path])?;
    let raw = std::fs::read(&full).ok()?;
    let size = run("/usr/bin/sips", &["-g", "pixelWidth", "-g", "pixelHeight", path])?;
    let number = |key: &str| size.lines().find_map(|line| line.trim().strip_prefix(key)?.trim().parse::<u32>().ok());
    let longest = width.and_then(|width| simulators::shrink_to(number("pixelWidth:")?, number("pixelHeight:")?, width));
    let Some(longest) = longest else { return Some((raw.clone(), raw)) };
    let small = scratch.join("small.jpg");
    let small_path = small.to_str()?;
    run("/usr/bin/sips", &["-Z", &longest.to_string(), "-s", "formatOptions", "70", path, "--out", small_path])?;
    Some((std::fs::read(&small).ok()?, raw))
}

/// Watches a booted simulator for a phone: a frame now, then each change, at most 15 a second,
/// until the task is dropped or the phone stops taking them. A simulator `simctl` doesn't list as
/// booted gets nothing.
pub fn watch(server: Rc<Server>, client: ClientId, udid: String, width: Option<u32>, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let wanted = udid.clone();
        let booted =
            cx.background_spawn(async move { list().into_iter().any(|simulator| simulator.udid == wanted) }).await;
        if !booted {
            send(&server, client, &ToPhone::Failed { message: "That simulator isn't running any more.".into() });
            return;
        }
        let scratch = Scratch(std::env::temp_dir().join(format!("akyba-sim-{}-{udid}", std::process::id())));
        let _ = std::fs::create_dir_all(&scratch.0);
        let id = simulators::frame_id(&udid);
        let mut last: Option<Vec<u8>> = None;
        loop {
            let started = Instant::now();
            let (target, folder) = (udid.clone(), scratch.0.clone());
            let taken = cx.background_spawn(async move { frame(&target, width, &folder) }).await;
            if let Some((sent, raw)) = taken
                && last.as_ref() != Some(&raw)
            {
                if !server.send_binary(client, protocol::frame(&id, &sent)) {
                    break;
                }
                last = Some(raw);
            }
            cx.background_executor().timer(FRAME_EVERY.saturating_sub(started.elapsed())).await;
        }
    })
}

/// The folder a watch keeps its frames in while it runs, removed when it stops, however it stops.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One simulator under the phone's fingers: its [`Fingers`](crate::machines::simulator::Fingers), and
/// what went wrong passed back to the phone that touched it last. Dropping it lets go.
pub struct Control {
    fingers: crate::machines::simulator::Fingers,
    /// Who touched it last: the phone a failure is told to.
    last: Rc<std::cell::Cell<Option<ClientId>>>,
    _failures: Task<()>,
}

impl Control {
    pub fn start(server: Rc<Server>, udid: String, cx: &mut App) -> Self {
        let (fingers, failures) = crate::machines::simulator::Fingers::start(udid);
        let last: Rc<std::cell::Cell<Option<ClientId>>> = Rc::default();
        let told = Rc::clone(&last);
        let task = cx.spawn(async move |_| {
            while let Ok(message) = failures.recv().await {
                if let Some(client) = told.get() {
                    send(&server, client, &ToPhone::Failed { message });
                }
            }
        });
        Self { fingers, last, _failures: task }
    }

    /// Passes the phone's input on; the helper checks it against the simulator's screen.
    pub fn input(&self, client: ClientId, input: &simulators::Input) {
        self.last.set(Some(client));
        self.fingers.send(input.clone());
    }
}
