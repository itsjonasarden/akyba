//! The iOS simulators booted on this Mac, for the phone to watch and, with `AXe`, to touch: from
//! `xcrun simctl`'s own lists, so only a simulator that's running can be named, and its screen's
//! size from its device type's profile, so the phone can send points.

use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

/// A booted simulator, as the phone lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Simulator {
    pub udid: String,
    pub name: String,
    /// `iOS 26.3`.
    pub runtime: String,
    /// Its screen in points, and how many pixels a point is.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

/// A booted simulator before its screen is known, and where its device type's profile is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Booted {
    pub udid: String,
    pub name: String,
    pub runtime: String,
    /// The device type's bundle, from `simctl list -j devicetypes`.
    pub bundle: Option<String>,
}

/// The booted simulators in `simctl list -j devices booted`, with their device types' bundles from
/// `simctl list -j devicetypes`.
pub fn booted(devices: &str, device_types: &str) -> Vec<Booted> {
    let (Ok(devices), Ok(types)) =
        (serde_json::from_str::<Value>(devices), serde_json::from_str::<Value>(device_types))
    else {
        return Vec::new();
    };
    let bundle_of = |identifier: &str| {
        types.get("devicetypes")?.as_array()?.iter().find_map(|kind| {
            (kind.get("identifier")?.as_str()? == identifier)
                .then(|| kind.get("bundlePath")?.as_str().map(str::to_owned))
                .flatten()
        })
    };
    let mut found = Vec::new();
    for (runtime, list) in devices.get("devices").and_then(Value::as_object).into_iter().flatten() {
        for device in list.as_array().into_iter().flatten() {
            let text = |key: &str| device.get(key).and_then(Value::as_str);
            if text("state") != Some("Booted") {
                continue;
            }
            let (Some(udid), Some(name)) = (text("udid"), text("name")) else { continue };
            found.push(Booted {
                udid: udid.to_owned(),
                name: name.to_owned(),
                runtime: runtime_name(runtime),
                bundle: text("deviceTypeIdentifier").and_then(bundle_of),
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-26-3` → `iOS 26.3`.
pub fn runtime_name(key: &str) -> String {
    let short = key.rsplit('.').next().unwrap_or(key);
    match short.split_once('-') {
        Some((os, version)) => format!("{os} {}", version.replace('-', ".")),
        None => short.to_owned(),
    }
}

/// A screen's size in pixels and its scale, from a device type's `profile.plist` (as JSON, from
/// `plutil -convert json`).
pub fn screen(profile: &str) -> Option<(f64, f64, f64)> {
    let profile: Value = serde_json::from_str(profile).ok()?;
    let number = |key: &str| profile.get(key).and_then(Value::as_f64);
    Some((number("mainScreenWidth")?, number("mainScreenHeight")?, number("mainScreenScale")?))
}

/// The simulator as the phone lists it: its screen in points.
pub fn listed(booted: Booted, (width, height, scale): (f64, f64, f64)) -> Simulator {
    Simulator {
        udid: booted.udid,
        name: booted.name,
        runtime: booted.runtime,
        width: width / scale,
        height: height / scale,
        scale,
    }
}

/// The longest side to shrink a `width` × `height` frame to so it's `wanted` wide, or `None` when
/// it's no wider than that already.
pub fn shrink_to(width: u32, height: u32, wanted: u32) -> Option<u32> {
    if wanted == 0 || wanted >= width {
        return None;
    }
    let longest = width.max(height);
    Some((u64::from(longest) * u64::from(wanted) / u64::from(width)).try_into().unwrap_or(u32::MAX))
}

/// What the phone does to a simulator, in its points.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Input {
    Tap {
        x: f64,
        y: f64,
    },
    Swipe {
        x: f64,
        y: f64,
        x2: f64,
        y2: f64,
        #[serde(default)]
        duration: Option<f64>,
    },
    /// A finger going down or coming up, for a long press or a drag the phone times itself.
    Touch {
        x: f64,
        y: f64,
        phase: Phase,
    },
    Button {
        button: Button,
    },
    Type {
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Button {
    Home,
    Lock,
    SideButton,
    Siri,
}

/// What `axe serve` is told for `input` (a line, without `--udid`), or why not: a point off the
/// simulator's screen (`width` × `height` points), or a duration past what a swipe takes. Typing
/// isn't a line: it goes to `axe type --stdin`, so no text is ever read as arguments.
pub fn axe_line(input: &Input, width: f64, height: f64) -> Result<Option<String>, &'static str> {
    let on_screen =
        |x: f64, y: f64| x.is_finite() && y.is_finite() && (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
    let point = |x: f64, y: f64| -> Result<(), &'static str> {
        if on_screen(x, y) { Ok(()) } else { Err("That point is off the simulator's screen.") }
    };
    Ok(Some(match *input {
        Input::Tap { x, y } => {
            point(x, y)?;
            format!("tap -x {x:.1} -y {y:.1}")
        }
        Input::Swipe { x, y, x2, y2, duration } => {
            point(x, y)?;
            point(x2, y2)?;
            let mut line = format!("swipe --start-x {x:.1} --start-y {y:.1} --end-x {x2:.1} --end-y {y2:.1}");
            if let Some(duration) = duration {
                if !(0.0..=10.0).contains(&duration) {
                    return Err("A swipe takes at most ten seconds.");
                }
                let _ = write!(line, " --duration {duration:.2}");
            }
            line
        }
        Input::Touch { x, y, phase } => {
            point(x, y)?;
            format!("touch -x {x:.1} -y {y:.1} {}", if phase == Phase::Down { "--down" } else { "--up" })
        }
        Input::Button { button } => format!(
            "button {}",
            match button {
                Button::Home => "home",
                Button::Lock => "lock",
                Button::SideButton => "side-button",
                Button::Siri => "siri",
            }
        ),
        Input::Type { .. } => return Ok(None),
    }))
}

/// A frame's binary id: the same shape as a pane's output, told apart by this prefix.
pub fn frame_id(udid: &str) -> String {
    format!("sim:{udid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICES: &str = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-26-3":[
        {"udid":"AAAA-1111","name":"iPhone 17 Pro","state":"Booted","deviceTypeIdentifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro"},
        {"udid":"BBBB-2222","name":"Spare","state":"Shutdown","deviceTypeIdentifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro"}]}}"#;
    const TYPES: &str = r#"{"devicetypes":[{"identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro","bundlePath":"/Library/Developer/CoreSimulator/Profiles/DeviceTypes/iPhone 17 Pro.simdevicetype"}]}"#;

    #[test]
    fn lists_only_booted_simulators_with_their_screens_in_points() {
        let found = booted(DEVICES, TYPES);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].udid.as_str(), found[0].runtime.as_str()), ("AAAA-1111", "iOS 26.3"));
        assert!(found[0].bundle.as_deref().is_some_and(|bundle| bundle.ends_with("iPhone 17 Pro.simdevicetype")));
        let size = screen(r#"{"mainScreenWidth":1206,"mainScreenHeight":2622,"mainScreenScale":3}"#).expect("a screen");
        let simulator = listed(found[0].clone(), size);
        assert_eq!((simulator.width, simulator.height, simulator.scale), (402.0, 874.0, 3.0));
        assert_eq!(booted("not json", TYPES), Vec::new());
    }

    #[test]
    fn inputs_become_axe_lines_only_on_the_screen() {
        let read = |json: &str| serde_json::from_str::<Input>(json).expect("an input");
        let line = |json: &str| axe_line(&read(json), 402.0, 874.0);
        assert_eq!(line(r#"{"action":"tap","x":100,"y":200.25}"#), Ok(Some("tap -x 100.0 -y 200.2".into())));
        assert_eq!(
            line(r#"{"action":"swipe","x":200,"y":600,"x2":200,"y2":300,"duration":0.3}"#),
            Ok(Some("swipe --start-x 200.0 --start-y 600.0 --end-x 200.0 --end-y 300.0 --duration 0.30".into()))
        );
        assert_eq!(
            line(r#"{"action":"touch","x":10,"y":10,"phase":"down"}"#),
            Ok(Some("touch -x 10.0 -y 10.0 --down".into()))
        );
        assert_eq!(line(r#"{"action":"button","button":"side-button"}"#), Ok(Some("button side-button".into())));
        assert_eq!(line(r#"{"action":"type","text":"hi; rm -rf ~"}"#), Ok(None), "typing never becomes a line");
        assert!(line(r#"{"action":"tap","x":500,"y":10}"#).is_err(), "off the screen");
        assert!(line(r#"{"action":"tap","x":-1,"y":10}"#).is_err());
        assert!(line(r#"{"action":"swipe","x":1,"y":1,"x2":2,"y2":2,"duration":99}"#).is_err());
        assert!(
            serde_json::from_str::<Input>(r#"{"action":"button","button":"reboot"}"#).is_err(),
            "only known buttons"
        );
    }

    #[test]
    fn frames_shrink_to_the_phones_width_only() {
        assert_eq!(shrink_to(1206, 2622, 900), Some(1956));
        assert_eq!(shrink_to(1206, 2622, 1400), None);
        assert_eq!(shrink_to(1206, 2622, 0), None);
        assert_eq!(frame_id("AAAA-1111"), "sim:AAAA-1111");
    }
}
