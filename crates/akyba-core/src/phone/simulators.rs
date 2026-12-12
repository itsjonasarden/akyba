//! The iOS simulators booted on this Mac, for the phone to watch and, with `AXe`, to touch: from
//! `xcrun simctl`'s own lists, so only a simulator that's running can be named, and its screen's
//! size from its device type's profile, so the phone can send points.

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
    fn frames_shrink_to_the_phones_width_only() {
        assert_eq!(shrink_to(1206, 2622, 900), Some(1956));
        assert_eq!(shrink_to(1206, 2622, 1400), None);
        assert_eq!(shrink_to(1206, 2622, 0), None);
        assert_eq!(frame_id("AAAA-1111"), "sim:AAAA-1111");
    }
}
