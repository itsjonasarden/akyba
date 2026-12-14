//! The iOS simulators booted on this Mac, for the phone to watch and touch: from
//! `xcrun simctl`'s own lists, so only a simulator that's running can be named, and its screen's
//! size from its device type's profile, so the phone can send points.

use serde::Serialize;
use serde_json::Value;

/// A booted simulator, as the phone lists it.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Simulator {
    pub udid: String,
    pub name: String,
    /// `iOS 26.3`.
    pub runtime: String,
    /// Its screen in points, and how many pixels a point is.
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    /// The pane whose agent may use it (its phone id), when one is chosen for one.
    pub pane: Option<String>,
    /// The linked Mac it's booted on (Machines), by its key here; none for this Mac's own. Never sent
    /// to a phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<u64>,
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
        pane: None,
        machine: None,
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
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Button {
    Home,
    Lock,
    SideButton,
    Siri,
}

/// What Akyba's simulator helper (`akyba-sim`) is told for `input`, a JSON line, or why not: a
/// point off the simulator's screen (`width` × `height` points), or a duration past what a swipe
/// takes. Text goes as a JSON string, so none is ever read as a command.
pub fn helper_command(input: &Input, width: f64, height: f64) -> Result<Value, &'static str> {
    let on_screen =
        |x: f64, y: f64| x.is_finite() && y.is_finite() && (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
    let point = |x: f64, y: f64| -> Result<(), &'static str> {
        if on_screen(x, y) { Ok(()) } else { Err("That point is off the simulator's screen.") }
    };
    Ok(match input {
        Input::Tap { x, y } => {
            point(*x, *y)?;
            serde_json::json!({ "do": "tap", "x": x, "y": y })
        }
        Input::Swipe { x, y, x2, y2, duration } => {
            point(*x, *y)?;
            point(*x2, *y2)?;
            let duration = duration.unwrap_or(0.3);
            if !(0.0..=10.0).contains(&duration) {
                return Err("A swipe takes at most ten seconds.");
            }
            serde_json::json!({ "do": "swipe", "x": x, "y": y, "x2": x2, "y2": y2, "duration": duration })
        }
        Input::Touch { x, y, phase } => {
            point(*x, *y)?;
            let phase = if *phase == Phase::Down { "down" } else { "up" };
            serde_json::json!({ "do": "touch", "x": x, "y": y, "phase": phase })
        }
        Input::Button { button } => serde_json::json!({ "do": "button", "button": match button {
            Button::Home => "home",
            Button::Lock => "lock",
            Button::SideButton => "side-button",
            Button::Siri => "siri",
        } }),
        Input::Type { text } => serde_json::json!({ "do": "type", "text": text }),
    })
}

/// A frame's binary id: the same shape as a pane's output, told apart by this prefix.
pub fn frame_id(udid: &str) -> String {
    format!("sim:{udid}")
}

/// The simulator a frame's id names, when it's a simulator's and not a pane's.
#[must_use]
pub fn udid_of_frame(id: &str) -> Option<&str> {
    id.strip_prefix("sim:")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_simulators_frames_from_a_panes() {
        assert_eq!(udid_of_frame(&frame_id("AAAA-1111")), Some("AAAA-1111"));
        assert_eq!(udid_of_frame("1-2"), None);
    }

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
    fn inputs_become_helper_commands_only_on_the_screen() {
        let read = |json: &str| serde_json::from_str::<Input>(json).expect("an input");
        let command = |json: &str| helper_command(&read(json), 402.0, 874.0);
        assert_eq!(
            command(r#"{"action":"tap","x":100,"y":200.25}"#),
            Ok(serde_json::json!({"do": "tap", "x": 100.0, "y": 200.25}))
        );
        assert_eq!(
            command(r#"{"action":"swipe","x":200,"y":600,"x2":200,"y2":300}"#),
            Ok(serde_json::json!({"do": "swipe", "x": 200.0, "y": 600.0, "x2": 200.0, "y2": 300.0, "duration": 0.3}))
        );
        assert_eq!(
            command(r#"{"action":"touch","x":10,"y":10,"phase":"down"}"#),
            Ok(serde_json::json!({"do": "touch", "x": 10.0, "y": 10.0, "phase": "down"}))
        );
        assert_eq!(
            command(r#"{"action":"button","button":"side-button"}"#),
            Ok(serde_json::json!({"do": "button", "button": "side-button"}))
        );
        assert_eq!(
            command(r#"{"action":"type","text":"hi; rm -rf ~"}"#),
            Ok(serde_json::json!({"do": "type", "text": "hi; rm -rf ~"})),
            "text stays a string"
        );
        assert!(command(r#"{"action":"tap","x":500,"y":10}"#).is_err(), "off the screen");
        assert!(command(r#"{"action":"tap","x":-1,"y":10}"#).is_err());
        assert!(command(r#"{"action":"swipe","x":1,"y":1,"x2":2,"y2":2,"duration":99}"#).is_err());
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
