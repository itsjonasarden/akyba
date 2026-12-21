//! The simulator tools Akyba gives the agents in its panes, so an agent building a phone app can
//! try its own changes: look at the screen, tap, swipe, type, press buttons, open and install the
//! app. Agents reach them through Akyba's MCP server (the `akyba-mcp` program), which asks
//! the Akyba window; Akyba acts only on the simulator the person chose for that pane, and nothing
//! before one is chosen. Here: the tools as MCP lists them, a call read into a [`Tool`] (checked
//! before anything runs), and the screen's elements as the agent reads them.

use std::fmt::Write as _;

use base64::Engine as _;
use serde_json::{Value, json};

/// The name the tools go by in an agent (`mcp__…simulator__tap`), and the word in the menus.
pub const SERVER: &str = "simulator";

/// What an agent's call asks for, checked.
#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    /// A screenshot and the elements on the screen.
    Screen,
    Tap(Target),
    Swipe {
        x: f64,
        y: f64,
        x2: f64,
        y2: f64,
        duration: f64,
    },
    /// Text into the focused field; `submit` presses Return after it.
    Type {
        text: String,
        submit: bool,
    },
    Button(Button),
    Launch {
        bundle_id: String,
        relaunch: bool,
    },
    /// An app built for the simulator (a `.app` folder), its path as the agent gave it.
    Install {
        path: String,
    },
    OpenUrl {
        url: String,
    },
}

/// Where an agent's finger went, in the simulator's points: what the person sees drawn over the
/// live screen as it happens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Tap { x: f64, y: f64 },
    Swipe { x: f64, y: f64, x2: f64, y2: f64 },
}

/// Where a tap goes: a point in the simulator's points, or an element found by what it says.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Point { x: f64, y: f64 },
    Label(String),
    Id(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Home,
    Lock,
    SideButton,
    Siri,
}

impl Button {
    /// Its name, as tools and the helper take it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Lock => "lock",
            Self::SideButton => "side-button",
            Self::Siri => "siri",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Home, Self::Lock, Self::SideButton, Self::Siri].into_iter().find(|button| button.name() == name)
    }
}

/// The tools, as MCP's `tools/list` answers.
#[must_use]
pub fn tools() -> Value {
    let point = |what: &str| json!({ "type": "number", "description": what });
    json!({ "tools": [
        {
            "name": "screen",
            "description": "See the iOS simulator this pane was given: a screenshot, and the elements on screen with their \
                labels, ids and frames in points (x, y, width, height). Look before you tap, and again after.",
            "inputSchema": { "type": "object", "properties": {} },
        },
        {
            "name": "tap",
            "description": "Tap the simulator: at a point (x, y in points, as the screen tool gives frames), or on the \
                element with that accessibility label or identifier.",
            "inputSchema": { "type": "object", "properties": {
                "x": point("From the left, in points."),
                "y": point("From the top, in points."),
                "label": { "type": "string", "description": "The element's accessibility label, as the screen tool lists it." },
                "id": { "type": "string", "description": "The element's accessibility identifier." },
            } },
        },
        {
            "name": "swipe",
            "description": "Drag a finger across the simulator from (x, y) to (x2, y2), in points: to scroll, swipe the \
                opposite way (up to scroll down).",
            "inputSchema": { "type": "object", "properties": {
                "x": point("Start, from the left."),
                "y": point("Start, from the top."),
                "x2": point("End, from the left."),
                "y2": point("End, from the top."),
                "duration": { "type": "number", "description": "Seconds, 0.3 when not given; at most 10." },
            }, "required": ["x", "y", "x2", "y2"] },
        },
        {
            "name": "type",
            "description": "Type text into the simulator's focused field (tap the field first).",
            "inputSchema": { "type": "object", "properties": {
                "text": { "type": "string" },
                "submit": { "type": "boolean", "description": "Press Return after the text." },
            }, "required": ["text"] },
        },
        {
            "name": "button",
            "description": "Press one of the simulator's hardware buttons.",
            "inputSchema": { "type": "object", "properties": {
                "button": { "type": "string", "enum": ["home", "lock", "side-button", "siri"] },
            }, "required": ["button"] },
        },
        {
            "name": "launch",
            "description": "Open an app on the simulator by its bundle identifier, starting it afresh when relaunch is true.",
            "inputSchema": { "type": "object", "properties": {
                "bundle_id": { "type": "string", "description": "As in the app's Info.plist, e.g. com.acme.web." },
                "relaunch": { "type": "boolean" },
            }, "required": ["bundle_id"] },
        },
        {
            "name": "install",
            "description": "Install an app built for the simulator (the .app folder xcodebuild makes for an iOS Simulator \
                destination). Then open it with launch.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": "The .app folder, absolute or from this pane's folder." },
            }, "required": ["path"] },
        },
        {
            "name": "open_url",
            "description": "Open a link on the simulator: a web page in Safari, or a deep link into an app.",
            "inputSchema": { "type": "object", "properties": {
                "url": { "type": "string" },
            }, "required": ["url"] },
        },
    ] })
}

/// An agent's call to `name` with `arguments`, or why it can't be done, in words the agent reads.
///
/// # Errors
/// An unknown tool, or arguments missing or out of reach.
pub fn parse(name: &str, arguments: &Value) -> Result<Tool, String> {
    let number = |key: &str| arguments.get(key).and_then(Value::as_f64).filter(|value| value.is_finite());
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
    let flag = |key: &str| arguments.get(key).and_then(Value::as_bool).unwrap_or(false);
    let needs = |key: &str| format!("{name} needs {key}.");
    match name {
        "screen" => Ok(Tool::Screen),
        "tap" => match (number("x"), number("y"), text("label"), text("id")) {
            (Some(x), Some(y), _, _) => Ok(Tool::Tap(Target::Point { x, y })),
            (_, _, Some(label), _) => Ok(Tool::Tap(Target::Label(label.to_owned()))),
            (_, _, _, Some(id)) => Ok(Tool::Tap(Target::Id(id.to_owned()))),
            _ => Err("tap needs x and y, a label or an id.".to_owned()),
        },
        "swipe" => {
            let (Some(x), Some(y), Some(x2), Some(y2)) = (number("x"), number("y"), number("x2"), number("y2")) else {
                return Err("swipe needs x, y, x2 and y2.".to_owned());
            };
            let duration = number("duration").unwrap_or(0.3);
            if !(0.0..=10.0).contains(&duration) {
                return Err("A swipe takes at most ten seconds.".to_owned());
            }
            Ok(Tool::Swipe { x, y, x2, y2, duration })
        }
        "type" => match arguments.get("text").and_then(Value::as_str) {
            Some(text) if !text.is_empty() => Ok(Tool::Type { text: text.to_owned(), submit: flag("submit") }),
            _ => Err(needs("text")),
        },
        "button" => text("button")
            .and_then(Button::named)
            .map(Tool::Button)
            .ok_or_else(|| "button is one of home, lock, side-button and siri.".to_owned()),
        "launch" => match text("bundle_id") {
            Some(id) if bundle_id(id) => Ok(Tool::Launch { bundle_id: id.to_owned(), relaunch: flag("relaunch") }),
            Some(_) => Err("That isn't a bundle identifier (letters, digits, dots and dashes).".to_owned()),
            None => Err(needs("bundle_id")),
        },
        "install" => match text("path") {
            Some(path)
                if std::path::Path::new(path.trim_end_matches('/'))
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("app")) =>
            {
                Ok(Tool::Install { path: path.to_owned() })
            }
            Some(_) => Err("install takes an app's .app folder.".to_owned()),
            None => Err(needs("path")),
        },
        "open_url" => match text("url") {
            Some(url) if url.contains(':') && !url.starts_with('-') && !url.chars().any(char::is_whitespace) => {
                Ok(Tool::OpenUrl { url: url.to_owned() })
            }
            Some(_) => Err("That isn't a link.".to_owned()),
            None => Err(needs("url")),
        },
        _ => Err(format!("There's no tool named {name}.")),
    }
}

/// A bundle identifier's characters: never anything a command could read as an option.
fn bundle_id(id: &str) -> bool {
    !id.starts_with(['-', '.']) && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// The simulator Akyba makes for a pane ("New simulator"): the newest iOS installed (from
/// `simctl list -j runtimes`) and, among its iPhones, the newest plain one ("iPhone 17" over
/// "iPhone 17 Pro Max"), else its newest iPhone. Its device type and runtime identifiers.
#[must_use]
pub fn fresh_device(runtimes: &str) -> Option<(String, String)> {
    let runtimes: Value = serde_json::from_str(runtimes).ok()?;
    let version = |runtime: &Value| -> Vec<u64> {
        runtime
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .split('.')
            .filter_map(|part| part.parse().ok())
            .collect()
    };
    let newest = runtimes
        .get("runtimes")?
        .as_array()?
        .iter()
        .filter(|runtime| runtime.get("isAvailable").and_then(Value::as_bool) == Some(true))
        .filter(|runtime| runtime.get("platform").and_then(Value::as_str) == Some("iOS"))
        .max_by_key(|runtime| version(runtime))?;
    let iphones: Vec<&Value> = newest
        .get("supportedDeviceTypes")?
        .as_array()?
        .iter()
        .filter(|kind| kind.get("productFamily").and_then(Value::as_str) == Some("iPhone"))
        .collect();
    let plain = |kind: &&Value| {
        kind.get("name")
            .and_then(Value::as_str)
            .and_then(|name| name.strip_prefix("iPhone "))
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()))
    };
    let chosen = iphones.iter().rev().find(|kind| plain(kind)).or_else(|| iphones.last())?;
    Some((chosen.get("identifier")?.as_str()?.to_owned(), newest.get("identifier")?.as_str()?.to_owned()))
}

/// The name of the simulator Akyba makes for a pane in `repo`: says whose it is.
#[must_use]
pub fn fresh_name(repo: &str) -> String {
    format!("{} · {repo}", crate::channel::Channel::current().name())
}

/// Whether the helper can type `text` key by key (a US keyboard's characters); anything else
/// is pasted instead.
#[must_use]
pub fn typeable(text: &str) -> bool {
    // Backspace (\u{8}) too: the person typing on the live simulator deletes with it.
    text.chars().all(|c| c.is_ascii_graphic() || matches!(c, ' ' | '\n' | '\t' | '\u{8}'))
}

/// One element of the helper's accessibility tree.
struct Element<'a> {
    role: &'a str,
    label: Option<&'a str>,
    value: Option<&'a str>,
    id: Option<&'a str>,
    frame: [f64; 4],
}

/// Every element of `tree` (the helper's `describe`), depth first, with its depth.
fn elements(tree: &Value) -> Vec<(usize, Element<'_>)> {
    fn walk<'a>(node: &'a Value, depth: usize, found: &mut Vec<(usize, Element<'a>)>) {
        let text = |key: &str| node.get(key).and_then(Value::as_str).filter(|text| !text.trim().is_empty());
        let mut frame = [0.0; 4];
        for (slot, value) in frame.iter_mut().zip(node.get("frame").and_then(Value::as_array).into_iter().flatten()) {
            *slot = value.as_f64().unwrap_or(0.0);
        }
        found.push((
            depth,
            Element {
                role: text("role").unwrap_or_default(),
                label: text("label"),
                value: text("value"),
                id: text("id"),
                frame,
            },
        ));
        for child in node.get("children").and_then(Value::as_array).into_iter().flatten() {
            walk(child, depth + 1, found);
        }
    }
    let mut found = Vec::new();
    walk(tree, 0, &mut found);
    found
}

/// The screen's elements as the agent reads them: one line each, indented by depth, with its role
/// (`AXButton` as `Button`), label, value, id and frame in points. Elements that say nothing (no
/// label, value or id) are left out, their children kept.
#[must_use]
pub fn compact(tree: &Value) -> String {
    let mut lines = Vec::new();
    let mut depth_of_kept: Vec<usize> = Vec::new();
    for (depth, element) in elements(tree) {
        while depth_of_kept.last().is_some_and(|kept| *kept >= depth) {
            depth_of_kept.pop();
        }
        if element.label.is_none() && element.value.is_none() && element.id.is_none() {
            continue;
        }
        let mut line = "  ".repeat(depth_of_kept.len());
        line.push_str(element.role.strip_prefix("AX").unwrap_or(element.role));
        if let Some(label) = element.label {
            let _ = write!(line, " \"{label}\"");
        }
        if let Some(value) = element.value {
            let _ = write!(line, " value=\"{value}\"");
        }
        if let Some(id) = element.id {
            let _ = write!(line, " id={id}");
        }
        let [x, y, width, height] = element.frame.map(f64::round);
        let _ = write!(line, " ({x}, {y}, {width}×{height})");
        lines.push(line);
        depth_of_kept.push(depth);
    }
    if lines.is_empty() { "Nothing on screen says what it is.".to_owned() } else { lines.join("\n") }
}

/// The middle of the element `target` names, in points: an id exactly; a label exactly, ignoring
/// case, else the first label that contains it. The smallest matching element wins, the one a
/// finger would hit.
#[must_use]
pub fn find(tree: &Value, target: &Target) -> Option<(f64, f64)> {
    let all = elements(tree);
    let middle = |element: &Element<'_>| {
        let [x, y, width, height] = element.frame;
        (width > 0.0 && height > 0.0).then(|| (x + width / 2.0, y + height / 2.0))
    };
    let smallest = |matches: &dyn Fn(&Element<'_>) -> bool| {
        all.iter()
            .map(|(_, element)| element)
            .filter(|element| matches(element) && middle(element).is_some())
            .min_by(|a, b| (a.frame[2] * a.frame[3]).total_cmp(&(b.frame[2] * b.frame[3])))
            .and_then(middle)
    };
    match target {
        Target::Point { x, y } => Some((*x, *y)),
        Target::Id(id) => smallest(&|element| element.id == Some(id.as_str())),
        Target::Label(label) => {
            let wanted = label.to_lowercase();
            smallest(&|element| element.label.is_some_and(|found| found.to_lowercase() == wanted)).or_else(|| {
                smallest(&|element| element.label.is_some_and(|found| found.to_lowercase().contains(&wanted)))
            })
        }
    }
}

/// A tool's answer in words, as MCP's `tools/call` returns it; an error when `failed`.
#[must_use]
pub fn said(text: &str, failed: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
}

/// The screen tool's answer: the screenshot (a JPEG) and the elements in words.
#[must_use]
pub fn screen(jpeg: &[u8], width: f64, height: f64, tree: Option<&Value>, why_not: Option<&str>) -> Value {
    let elements = match (tree, why_not) {
        (Some(tree), _) => compact(tree),
        (None, Some(why)) => format!("The elements couldn't be read: {why}"),
        (None, None) => String::new(),
    };
    let words = format!("The screen is {width}×{height} points; frames are (x, y, width×height).\n{elements}");
    json!({ "content": [
        { "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(jpeg), "mimeType": "image/jpeg" },
        { "type": "text", "text": words },
    ], "isError": false })
}

/// Where a `screen` (width, height, in points) goes in a `room` of the given size: as large as
/// fits with `margin` clear on every side, its own proportions kept, in the middle. Whole points,
/// with the spare split evenly on each side, so it sits centred to the pixel. Returns
/// (x, y, width, height) from the room's corner; none when the room has no space for it.
pub fn fit(room: (f32, f32), screen: (f64, f64), margin: f32) -> Option<(f32, f32, f32, f32)> {
    let (room_width, room_height) = (room.0.floor(), room.1.floor());
    #[expect(clippy::cast_possible_truncation, reason = "a screen's proportions fit an f32")]
    let ratio = (screen.1 / screen.0.max(1.)) as f32;
    let (widest, tallest) = (room_width - margin * 2., room_height - margin * 2.);
    if widest < 1. || tallest < 1. || ratio <= 0. {
        return None;
    }
    let (mut width, mut height) = if widest * ratio <= tallest {
        (widest, (widest * ratio).floor())
    } else {
        let width = (tallest / ratio).floor();
        (width, (width * ratio).floor())
    };
    // An odd spare can't split into two whole halves: a point less takes it up.
    let odd = |spare: f32| spare.rem_euclid(2.) > 0.5;
    if odd(room_width - width) {
        width -= 1.;
    }
    if odd(room_height - height) {
        height -= 1.;
    }
    if width < 1. || height < 1. {
        return None;
    }
    Some(((room_width - width) / 2., (room_height - height) / 2., width, height))
}

/// Where a screenshot of the simulator `name` goes in `folder`, taken at `stamp` (as macOS names its
/// own: "2026-12-17 at 20.04.08"): "iPhone 17 Pro 2026-12-17 at 20.04.08.png", with " 2", " 3" and on
/// after it when that name is taken. A name that couldn't be a file's loses its slashes and colons.
pub fn screenshot_file(
    folder: &std::path::Path,
    name: &str,
    stamp: &str,
    taken: impl Fn(&std::path::Path) -> bool,
) -> std::path::PathBuf {
    let base: String = format!("{name} {stamp}").chars().map(|c| if c == '/' || c == ':' { '-' } else { c }).collect();
    let mut path = folder.join(format!("{base}.png"));
    let mut number = 2;
    while taken(&path) {
        path = folder.join(format!("{base} {number}.png"));
        number += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_fits_whole_and_centred_with_even_spare() {
        // A tall panel: the width decides; spare is even on both axes.
        let (x, y, w, h) = fit((296., 900.), (402., 874.), 5.).expect("room enough");
        assert_eq!((x, w), (5., 286.));
        assert_eq!(x * 2. + w, 296.);
        assert_eq!(y * 2. + h, 900.);
        assert!(w.fract() == 0. && h.fract() == 0. && x.fract() == 0. && y.fract() == 0.);
        // A short panel: the height decides, and the width shrinks to match.
        let (x, y, w, h) = fit((296.5, 300.), (402., 874.), 5.).expect("room enough");
        assert_eq!(y * 2. + h, 300.);
        assert_eq!(x * 2. + w, 296.);
        assert!(h <= 290. && w < 286.);
    }

    #[test]
    fn no_room_no_screen() {
        assert_eq!(fit((0., 0.), (402., 874.), 5.), None);
        assert_eq!(fit((8., 900.), (402., 874.), 5.), None);
    }

    fn tree() -> Value {
        json!({ "role": "AXApplication", "label": "Settings", "frame": [0, 0, 402, 874], "children": [
            { "role": "AXGroup", "label": null, "frame": [0, 0, 402, 874], "children": [
                { "role": "AXButton", "label": "General", "id": "com.apple.settings.general",
                  "frame": [16, 380.3, 370, 52], "children": [] },
                { "role": "AXButton", "label": "General & More", "frame": [16, 432, 370, 52], "children": [] },
                { "role": "AXTextField", "label": "Search", "value": "Wi-Fi", "frame": [40, 800, 300, 44], "children": [] },
            ] },
        ] })
    }

    #[test]
    fn calls_are_checked_before_anything_runs() {
        let call = |name: &str, arguments: Value| parse(name, &arguments);
        assert_eq!(call("screen", json!({})), Ok(Tool::Screen));
        assert_eq!(call("tap", json!({"x": 10, "y": 20.5})), Ok(Tool::Tap(Target::Point { x: 10.0, y: 20.5 })));
        assert_eq!(call("tap", json!({"label": " General "})), Ok(Tool::Tap(Target::Label("General".into()))));
        assert!(call("tap", json!({"x": 10})).is_err(), "a point needs both");
        assert_eq!(
            call("swipe", json!({"x": 1, "y": 2, "x2": 3, "y2": 4})),
            Ok(Tool::Swipe { x: 1.0, y: 2.0, x2: 3.0, y2: 4.0, duration: 0.3 })
        );
        assert!(call("swipe", json!({"x": 1, "y": 2, "x2": 3, "y2": 4, "duration": 60})).is_err());
        assert_eq!(
            call("type", json!({"text": "hi there", "submit": true})),
            Ok(Tool::Type { text: "hi there".into(), submit: true })
        );
        assert_eq!(call("button", json!({"button": "side-button"})), Ok(Tool::Button(Button::SideButton)));
        assert!(call("button", json!({"button": "reboot"})).is_err());
        assert_eq!(
            call("launch", json!({"bundle_id": "com.acme.web"})),
            Ok(Tool::Launch { bundle_id: "com.acme.web".into(), relaunch: false })
        );
        assert!(call("launch", json!({"bundle_id": "--erase"})).is_err(), "never read as an option");
        assert!(call("launch", json!({"bundle_id": "com.acme; rm -rf ~"})).is_err());
        assert_eq!(
            call("install", json!({"path": "build/Acme.app/"})),
            Ok(Tool::Install { path: "build/Acme.app/".into() })
        );
        assert!(call("install", json!({"path": "Acme.ipa"})).is_err());
        assert_eq!(call("open_url", json!({"url": "acme://cart"})), Ok(Tool::OpenUrl { url: "acme://cart".into() }));
        assert!(call("open_url", json!({"url": "--help"})).is_err());
        assert!(call("erase", json!({})).is_err(), "only the tools listed");
    }

    #[test]
    fn every_listed_tool_can_be_called() {
        let listed = tools();
        let names: Vec<&str> =
            listed["tools"].as_array().expect("a list").iter().filter_map(|tool| tool["name"].as_str()).collect();
        assert_eq!(names, ["screen", "tap", "swipe", "type", "button", "launch", "install", "open_url"]);
        for name in names {
            assert!(parse(name, &json!({})).map_or_else(|why| !why.starts_with("There's no tool"), |_| true));
        }
    }

    #[test]
    fn the_screen_reads_as_lines_of_what_it_says() {
        assert_eq!(
            compact(&tree()),
            "Application \"Settings\" (0, 0, 402×874)\n  \
             Button \"General\" id=com.apple.settings.general (16, 380, 370×52)\n  \
             Button \"General & More\" (16, 432, 370×52)\n  \
             TextField \"Search\" value=\"Wi-Fi\" (40, 800, 300×44)"
        );
        assert_eq!(compact(&json!({"role": "AXGroup", "frame": [0, 0, 1, 1]})), "Nothing on screen says what it is.");
    }

    #[test]
    fn elements_are_found_by_id_or_label() {
        let tree = tree();
        assert_eq!(find(&tree, &Target::Id("com.apple.settings.general".into())), Some((201.0, 406.3)));
        assert_eq!(find(&tree, &Target::Label("general".into())), Some((201.0, 406.3)), "exactly first");
        assert_eq!(find(&tree, &Target::Label("more".into())), Some((201.0, 458.0)), "then contained");
        assert_eq!(find(&tree, &Target::Label("Bluetooth".into())), None);
        assert_eq!(find(&tree, &Target::Point { x: 1.0, y: 2.0 }), Some((1.0, 2.0)));
    }

    #[test]
    fn a_fresh_simulator_is_the_newest_plain_iphone_on_the_newest_ios() {
        let runtimes = r#"{"runtimes":[
            {"identifier":"rt.iOS-18-6","platform":"iOS","version":"18.6","isAvailable":true,
             "supportedDeviceTypes":[{"identifier":"dt.iPhone-16","name":"iPhone 16","productFamily":"iPhone"}]},
            {"identifier":"rt.iOS-26-3","platform":"iOS","version":"26.3.1","isAvailable":true,
             "supportedDeviceTypes":[
                {"identifier":"dt.iPhone-17","name":"iPhone 17","productFamily":"iPhone"},
                {"identifier":"dt.iPhone-17-Pro-Max","name":"iPhone 17 Pro Max","productFamily":"iPhone"},
                {"identifier":"dt.iPad-Air","name":"iPad Air","productFamily":"iPad"}]},
            {"identifier":"rt.iOS-27-0","platform":"iOS","version":"27.0","isAvailable":false,"supportedDeviceTypes":[]},
            {"identifier":"rt.watchOS-12","platform":"watchOS","version":"30.0","isAvailable":true,"supportedDeviceTypes":[]}
        ]}"#;
        assert_eq!(fresh_device(runtimes), Some(("dt.iPhone-17".into(), "rt.iOS-26-3".into())));
        assert_eq!(fresh_device(r#"{"runtimes":[]}"#), None);
        assert_eq!(fresh_name("acme-web"), "Akyba · acme-web");
    }

    #[test]
    fn only_a_us_keyboards_characters_are_typed() {
        assert!(typeable("Wi-Fi & (test) #1?\n"));
        assert!(typeable("\u{8}"), "Backspace");
        assert!(!typeable("héllo"));
        assert!(!typeable("✓"));
    }

    #[test]
    fn answers_are_mcp_content() {
        assert_eq!(said("Tapped.", false), json!({"content": [{"type": "text", "text": "Tapped."}], "isError": false}));
        let shot = screen(b"jpeg", 402.0, 874.0, None, Some("not yet"));
        assert_eq!(shot["content"][0]["data"], "anBlZw==");
        assert!(shot["content"][1]["text"].as_str().is_some_and(|text| text.contains("couldn't be read: not yet")));
    }

    #[test]
    fn a_screenshot_is_named_as_macos_names_its_own_and_never_overwrites() {
        let folder = std::path::Path::new("/Users/someone/Downloads");
        let first = screenshot_file(folder, "iPhone 17 Pro", "2026-12-17 at 20.04.08", |_| false);
        assert_eq!(first, folder.join("iPhone 17 Pro 2026-12-17 at 20.04.08.png"));
        let taken = [first.clone(), folder.join("iPhone 17 Pro 2026-12-17 at 20.04.08 2.png")];
        let third =
            screenshot_file(folder, "iPhone 17 Pro", "2026-12-17 at 20.04.08", |path| taken.iter().any(|t| t == path));
        assert_eq!(third, folder.join("iPhone 17 Pro 2026-12-17 at 20.04.08 3.png"));
        let odd = screenshot_file(folder, "iPad: A/B", "now", |_| false);
        assert_eq!(odd, folder.join("iPad- A-B now.png"));
    }
}
