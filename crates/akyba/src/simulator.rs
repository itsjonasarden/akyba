//! The iOS simulators Akyba drives, for the phone's fingers and the agents' simulator tools alike:
//! the booted ones, read with `simctl`, and one `akyba-sim` helper for each simulator in use, kept
//! open and shared, so a phone and an agent on the same simulator take turns. The helper is
//! Akyba's own (`helpers/akyba-sim.m`) and needs nothing installed beyond Xcode. Everything here
//! blocks: callers run it off the main thread.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};

use akyba_core::phone::simulators::{self, Simulator};
use akyba_core::simulator::{self as tools, Target, Tool};
use serde_json::{Value, json};

/// A program's output when it succeeds.
pub fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The booted simulators with their screens.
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

/// The helper: beside Akyba in Akyba.app, else where this build made it (run from source).
pub fn helper_path() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("akyba-sim")));
    beside
        .filter(|path| path.is_file())
        .or_else(|| option_env!("AKYBA_SIM_BUILT").map(PathBuf::from))
        .filter(|path| path.is_file())
}

/// Akyba's MCP server, which the agents start: beside Akyba, in Akyba.app as in a build.
pub fn mcp_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("akyba-mcp")).filter(|path| path.is_file())
}

/// One running helper: a command a line in, an answer a line out.
struct Helper {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Helper {
    fn start(simulator: &Simulator) -> Result<Self, String> {
        let program = helper_path().ok_or("Akyba's simulator helper is missing from this build.")?;
        let mut child = Command::new(program)
            .args([&simulator.udid, &simulator.width.to_string(), &simulator.height.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Akyba's simulator helper wouldn't start.")?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("Akyba's simulator helper wouldn't start.".to_owned());
        };
        let mut helper = Self { child, input, output: BufReader::new(output) };
        // Its first line says whether it found the simulator.
        let ready = helper.read().ok_or("Akyba's simulator helper stopped.")?;
        match failure(&ready) {
            Some(why) => Err(why),
            None => Ok(helper),
        }
    }

    fn read(&mut self) -> Option<Value> {
        let mut line = String::new();
        self.output.read_line(&mut line).ok().filter(|read| *read > 0)?;
        serde_json::from_str(&line).ok()
    }

    fn ask(&mut self, command: &Value) -> Option<Value> {
        writeln!(self.input, "{command}").ok()?;
        self.read()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Why a helper's answer says it didn't work, or nothing when it did.
fn failure(answer: &Value) -> Option<String> {
    (answer.get("ok").and_then(Value::as_bool) != Some(true))
        .then(|| answer.get("error").and_then(Value::as_str).unwrap_or("The simulator didn't take that.").to_owned())
}

/// Each simulator's helper, by UDID: started on first use, started again when it has stopped.
static HELPERS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Mutex::default);

/// A simulator's helper, when one runs: taken by one caller at a time.
type Slot = Arc<Mutex<Option<Helper>>>;

/// Tells `simulator`'s helper `command`, and returns its answer, or why it didn't work.
pub fn ask(simulator: &Simulator, command: &Value) -> Result<Value, String> {
    let slot = {
        let mut helpers = HELPERS.lock().map_err(|_| "The simulator's helper is stuck.")?;
        Arc::clone(helpers.entry(simulator.udid.clone()).or_default())
    };
    let mut helper = slot.lock().map_err(|_| "The simulator's helper is stuck.")?;
    // A helper that stopped (the simulator restarted, say) is started again, once.
    for _ in 0..2 {
        if helper.is_none() {
            *helper = Some(Helper::start(simulator)?);
        }
        if let Some(answer) = helper.as_mut().and_then(|running| running.ask(command)) {
            return match failure(&answer) {
                Some(why) => Err(why),
                None => Ok(answer),
            };
        }
        *helper = None;
    }
    Err("Akyba's simulator helper stopped.".to_owned())
}

/// `simctl` with `args`, or what it said went wrong, in its last line.
fn simctl(args: &[&str], input: Option<&str>) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/xcrun")
        .arg("simctl")
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Xcode's simctl wouldn't start. Is Xcode installed?")?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(text.as_bytes()).map_err(|_| "simctl didn't take the text.")?;
    }
    let output = child.wait_with_output().map_err(|_| "simctl stopped.")?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let last = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("simctl didn't do it.");
    Err(last.trim().to_owned())
}

/// Puts `text` on the simulator's pasteboard and pastes it (Command-V): for text with characters a
/// US keyboard hasn't.
pub fn paste(simulator: &Simulator, text: &str) -> Result<(), String> {
    simctl(&["pbcopy", &simulator.udid], Some(text))?;
    ask(simulator, &json!({ "do": "paste" })).map(|_| ())
}

/// The simulator's screen now, as a JPEG at its size in points (enough to read, small to send).
fn screenshot(simulator: &Simulator) -> Result<Vec<u8>, String> {
    static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let number = TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("akyba-screen-{}-{number}.jpg", std::process::id()));
    let path = file.to_string_lossy().into_owned();
    let taken = simctl(&["io", &simulator.udid, "screenshot", "--type=jpeg", &path], None).and_then(|()| {
        let longest = simulator.width.max(simulator.height).round().to_string();
        run("/usr/bin/sips", &["-Z", &longest, "-s", "formatOptions", "70", &path])
            .ok_or_else(|| "The screenshot couldn't be made smaller.".to_owned())?;
        std::fs::read(&file).map_err(|_| "The screenshot couldn't be read.".to_owned())
    });
    let _ = std::fs::remove_file(&file);
    taken
}

/// What an agent's `tool` does on the simulator `udid`, as MCP's answer to the agent: done, or
/// why not. `folder` is the pane's, where a relative app path starts.
pub fn use_tool(udid: &str, tool: &Tool, folder: &Path) -> Value {
    let Some(simulator) = list().into_iter().find(|simulator| simulator.udid == udid) else {
        return tools::said(
            "This pane's simulator isn't running. Start it in Xcode or Simulator, or choose another in the pane's ⋯ menu.",
            true,
        );
    };
    match act(&simulator, tool, folder) {
        Ok(answer) => answer,
        Err(why) => tools::said(&why, true),
    }
}

fn act(simulator: &Simulator, tool: &Tool, folder: &Path) -> Result<Value, String> {
    let udid = simulator.udid.as_str();
    let done = |words: String| Ok(tools::said(&words, false));
    match tool {
        Tool::Screen => {
            let jpeg = screenshot(simulator)?;
            let described = ask(simulator, &json!({ "do": "describe" }));
            let tree = described.as_ref().ok().and_then(|answer| answer.get("tree"));
            Ok(tools::screen(
                &jpeg,
                simulator.width,
                simulator.height,
                tree,
                described.as_ref().err().map(String::as_str),
            ))
        }
        Tool::Tap(target) => {
            let (x, y) = match target {
                Target::Point { x, y } => (*x, *y),
                Target::Label(_) | Target::Id(_) => {
                    // A screen still changing (an app opening) may not show it yet: a second look.
                    let mut found = None;
                    for attempt in 0..2 {
                        if attempt > 0 {
                            std::thread::sleep(std::time::Duration::from_secs(1));
                        }
                        let described = ask(simulator, &json!({ "do": "describe" }))?;
                        found = tools::find(described.get("tree").unwrap_or(&Value::Null), target);
                        if found.is_some() {
                            break;
                        }
                    }
                    found.ok_or_else(|| match target {
                        Target::Id(id) => format!("Nothing on screen has the id {id}. Look with screen first."),
                        _ => "Nothing on screen has that label. Look with screen first.".to_owned(),
                    })?
                }
            };
            ask(simulator, &json!({ "do": "tap", "x": x, "y": y }))?;
            done(format!("Tapped ({x:.0}, {y:.0})."))
        }
        Tool::Swipe { x, y, x2, y2, duration } => {
            ask(simulator, &json!({ "do": "swipe", "x": x, "y": y, "x2": x2, "y2": y2, "duration": duration }))?;
            done("Swiped.".to_owned())
        }
        Tool::Type { text, submit } => {
            if tools::typeable(text) {
                ask(simulator, &json!({ "do": "type", "text": text }))?;
            } else {
                paste(simulator, text)?;
            }
            if *submit {
                ask(simulator, &json!({ "do": "type", "text": "\n" }))?;
            }
            done(if *submit { "Typed it and pressed Return." } else { "Typed." }.to_owned())
        }
        Tool::Button(button) => {
            ask(simulator, &json!({ "do": "button", "button": button.name() }))?;
            done(format!("Pressed {}.", button.name()))
        }
        Tool::Launch { bundle_id, relaunch } => {
            let mut args = vec!["launch"];
            if *relaunch {
                args.push("--terminate-running-process");
            }
            args.extend([udid, bundle_id.as_str()]);
            simctl(&args, None)?;
            // The app takes a moment to draw: the agent's next look should see it.
            std::thread::sleep(std::time::Duration::from_millis(1500));
            done(format!("Opened {bundle_id}."))
        }
        Tool::Install { path } => {
            let app = folder.join(path);
            if !app.is_dir() {
                return Err(format!("There's no app at {}.", app.display()));
            }
            simctl(&["install", udid, &app.to_string_lossy()], None)?;
            done(format!("Installed {}.", app.file_name().map(|name| name.to_string_lossy()).unwrap_or_default()))
        }
        Tool::OpenUrl { url } => {
            simctl(&["openurl", udid, url], None)?;
            done(format!("Opened {url}."))
        }
    }
}
