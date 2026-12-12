//! The iOS simulators booted on the Mac, for a phone: their list, and a booted one's screen as
//! JPEG frames, read from the simulator itself with `simctl` (never the Mac's screen) while a
//! phone watches. Touching them back goes through `AXe` when it's installed.

use std::rc::Rc;
use std::time::{Duration, Instant};

use akyba_core::phone::protocol::{self, ToPhone};
use akyba_core::phone::simulators::{self, Simulator};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _, Task};

/// The fastest frames go: one every this long at most.
const FRAME_EVERY: Duration = Duration::from_millis(66);

fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The booted simulators with their screens. Blocks.
pub fn list() -> Vec<Simulator> {
    let (Some(devices), Some(types)) = (
        run("/usr/bin/xcrun", &["simctl", "list", "-j", "devices", "booted"]),
        run("/usr/bin/xcrun", &["simctl", "list", "-j", "devicetypes"]),
    ) else {
        return Vec::new();
    };
    simulators::booted(&devices, &types)
        .into_iter()
        .filter_map(|booted| {
            let profile = format!("{}/Contents/Resources/profile.plist", booted.bundle.as_deref()?);
            let size = simulators::screen(&run("/usr/bin/plutil", &["-convert", "json", "-o", "-", &profile])?)?;
            Some(simulators::listed(booted, size))
        })
        .collect()
}

/// Whether `AXe`, which touches a simulator, is installed: on the login shell's PATH. Blocks.
pub fn axe() -> bool {
    std::process::Command::new("axe")
        .arg("--version")
        .env("PATH", crate::lsp::login_path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

/// Sends the booted simulators, read off the main thread.
pub fn simulators(server: Rc<Server>, client: ClientId, cx: &mut App) {
    let read = cx.background_spawn(async { (list(), axe()) });
    cx.spawn(async move |_| {
        let (simulators, control) = read.await;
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

/// The install line the phone shows when `AXe` isn't on the Mac; Akyba never installs it.
const INSTALL_AXE: &str = "Install AXe to control the simulator: brew install cameroncooke/axe/axe";

/// What goes to a simulator's `axe`: a line for `axe serve`, or text to type.
enum Command {
    Serve(String),
    Type(String),
}

/// One simulator under the phone's fingers: a thread that runs `axe serve` for it, and passes back
/// what went wrong to the phone that asked. Dropping it ends the thread, which closes `axe`.
pub struct Control {
    commands: std::sync::mpsc::Sender<(ClientId, Command)>,
    /// The simulator's screen in points, once the thread has read it: points past it are refused.
    size: Screen,
    _failures: Task<()>,
}

/// A simulator's screen in points, shared with its control thread.
type Screen = std::sync::Arc<std::sync::Mutex<Option<(f64, f64)>>>;

impl Control {
    /// Starts controlling `udid`: the thread checks it's booted and that `AXe` is there first, and
    /// answers every input with why not when either isn't.
    pub fn start(server: Rc<Server>, udid: String, cx: &mut App) -> Self {
        let (commands, received) = std::sync::mpsc::channel::<(ClientId, Command)>();
        let (failed, failures) = async_channel::unbounded::<(ClientId, String)>();
        let path = crate::lsp::login_path();
        let size = Screen::default();
        let known = std::sync::Arc::clone(&size);
        let _ = std::thread::Builder::new()
            .name("akyba-simulator".into())
            .spawn(move || control(&udid, &path, &known, &received, &failed));
        let task = cx.spawn(async move |_| {
            while let Ok((client, message)) = failures.recv().await {
                send(&server, client, &ToPhone::Failed { message });
            }
        });
        Self { commands, size, _failures: task }
    }

    /// Passes the phone's input on, checked against the simulator's screen first.
    pub fn input(&self, client: ClientId, input: &simulators::Input) -> Result<(), &'static str> {
        let (width, height) = self.size.lock().ok().and_then(|size| *size).unwrap_or((f64::MAX, f64::MAX));
        let command = match simulators::axe_line(input, width, height)? {
            Some(line) => Command::Serve(line),
            None => match input {
                simulators::Input::Type { text } => Command::Type(text.clone()),
                _ => return Ok(()),
            },
        };
        let _ = self.commands.send((client, command));
        Ok(())
    }
}

/// The control thread: `axe serve` for `udid` while commands come, each command's failure passed
/// back. Blocks until the [`Control`] is dropped.
fn control(
    udid: &str,
    path: &str,
    size: &Screen,
    received: &std::sync::mpsc::Receiver<(ClientId, Command)>,
    failed: &async_channel::Sender<(ClientId, String)>,
) {
    use std::io::{BufRead as _, Write as _};
    let refuse_all = |why: &str| {
        while let Ok((client, _)) = received.recv() {
            let _ = failed.send_blocking((client, why.to_owned()));
        }
    };
    let Some(simulator) = list().into_iter().find(|simulator| simulator.udid == udid) else {
        return refuse_all("That simulator isn't running any more.");
    };
    if let Ok(mut known) = size.lock() {
        *known = Some((simulator.width, simulator.height));
    }
    let spawned = std::process::Command::new("axe")
        .args(["serve", "--udid", udid])
        .env("PATH", path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut serve) = spawned else { return refuse_all(INSTALL_AXE) };
    let (Some(mut stdin), Some(stdout)) = (serve.stdin.take(), serve.stdout.take()) else { return };
    // Who sent the line each answer is for, in order: serve answers each line with one line.
    let waiting: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<ClientId>>> = std::sync::Arc::default();
    let answers = std::sync::Arc::clone(&waiting);
    let told = failed.clone();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines().map_while(Result::ok) {
            let Ok(answer) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            // The ready line answers nothing.
            if answer.get("command").is_none() {
                continue;
            }
            let client = answers.lock().ok().and_then(|mut waiting| waiting.pop_front());
            if answer.get("didError").and_then(serde_json::Value::as_bool) == Some(true)
                && let Some(client) = client
            {
                let message = answer
                    .pointer("/error/message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("The simulator didn't take that.");
                let _ = told.send_blocking((client, message.to_owned()));
            }
        }
    });
    while let Ok((client, command)) = received.recv() {
        match command {
            Command::Serve(line) => {
                if let Ok(mut waiting) = waiting.lock() {
                    waiting.push_back(client);
                }
                if writeln!(stdin, "{line}").is_err() {
                    let _ = failed.send_blocking((client, "The simulator's control stopped.".to_owned()));
                    break;
                }
            }
            Command::Type(text) => {
                let typed = std::process::Command::new("axe")
                    .args(["type", "--stdin", "--udid", udid])
                    .env("PATH", path)
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .and_then(|mut child| {
                        if let Some(mut input) = child.stdin.take() {
                            input.write_all(text.as_bytes())?;
                        }
                        child.wait()
                    });
                if !typed.is_ok_and(|status| status.success()) {
                    let _ = failed.send_blocking((client, "The simulator didn't take that text.".to_owned()));
                }
            }
        }
    }
    drop(stdin);
    let _ = serve.kill();
    let _ = serve.wait();
}
