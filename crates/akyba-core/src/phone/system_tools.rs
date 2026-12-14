//! What the Mac says about itself through its own tools, readable without an administrator:
//! the GPU's use and the disks' bytes from `ioreg`, the battery from its `AppleSmartBattery`, and
//! memory pressure from `sysctl`. Each reader is a plain function over the tool's text, so it's
//! tested without the tool; `run` is the only part that starts a process.

use std::process::Command;

use super::stats::{Battery, Pressure};

/// A tool's output, or None when it didn't run or failed.
pub fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `ioreg` lists of one class's objects, as the Sampler reads them.
pub fn ioreg(class: &str) -> Option<String> {
    run("/usr/sbin/ioreg", &["-r", "-c", class, "-d", "1"])
}

/// Every value written for `key` in `ioreg`'s text. A key at the top of an object is written
/// `"Key" = value` on its own line; one inside a dictionary `"Key"=value`. `nested` picks which,
/// since a battery repeats some top-level keys inside its `BatteryData`.
fn values<'a>(text: &'a str, key: &str, nested: bool) -> Vec<&'a str> {
    let needle = if nested { format!("\"{key}\"=") } else { format!("\"{key}\" = ") };
    text.match_indices(&needle)
        .map(|(at, _)| {
            let rest = &text[at + needle.len()..];
            let end = rest.find([',', '}', '\n']).unwrap_or(rest.len());
            rest[..end].trim()
        })
        .collect()
}

fn number(text: &str, key: &str, nested: bool) -> Option<u64> {
    values(text, key, nested).into_iter().find_map(|value| value.parse().ok())
}

fn yes(text: &str, key: &str) -> Option<bool> {
    values(text, key, false).into_iter().find_map(|value| match value {
        "Yes" => Some(true),
        "No" => Some(false),
        _ => None,
    })
}

/// The busiest GPU's use in percent, from `IOAccelerator`'s `PerformanceStatistics`.
pub fn gpu(ioreg: &str) -> Option<u8> {
    values(ioreg, "Device Utilization %", true)
        .into_iter()
        .filter_map(|value| value.parse::<u64>().ok())
        .max()
        .map(|percent| u8::try_from(percent.min(100)).unwrap_or(100))
}

/// Bytes read and written since the Mac started, over every disk (`IOBlockStorageDriver`).
pub fn disk_bytes(ioreg: &str) -> Option<(u64, u64)> {
    let sum = |key| {
        values(ioreg, key, true).into_iter().filter_map(|value| value.parse::<u64>().ok()).reduce(u64::saturating_add)
    };
    Some((sum("Bytes (Read)")?, sum("Bytes (Write)")?))
}

/// The kernel's memory pressure (`kern.memorystatus_vm_pressure_level`: 1, 2 or 4).
pub fn pressure(sysctl: &str) -> Option<Pressure> {
    match sysctl.trim().parse::<u8>().ok()? {
        1 => Some(Pressure::Normal),
        2 => Some(Pressure::Warn),
        4 => Some(Pressure::Critical),
        _ => None,
    }
}

/// The battery from `AppleSmartBattery`, or None on a Mac without one. Its minutes are to full
/// while charging, to empty on battery, and none when macOS doesn't know yet (65535).
pub fn battery(ioreg: &str) -> Option<Battery> {
    let current = number(ioreg, "CurrentCapacity", false)?;
    // Apple silicon counts in percent (a maximum of 100); Intel Macs in mAh.
    let max = number(ioreg, "MaxCapacity", false).filter(|max| *max > 0)?;
    let percent = u8::try_from((current * 100 / max).min(100)).unwrap_or(100);
    let charging = yes(ioreg, "IsCharging").unwrap_or(false);
    let on_power = yes(ioreg, "ExternalConnected").unwrap_or(charging);
    let minutes = match (charging, on_power) {
        (true, _) => number(ioreg, "AvgTimeToFull", false),
        (false, false) => number(ioreg, "AvgTimeToEmpty", false),
        (false, true) => None,
    };
    let minutes = minutes.filter(|minutes| *minutes > 0 && *minutes < 65_535).and_then(|m| u32::try_from(m).ok());
    Some(Battery { percent, charging, on_power, minutes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPU: &str = r#"+-o AGXAcceleratorG14X  <class AGXAcceleratorG14X, id 0x1000004a1>
    {
      "PerformanceStatistics" = {"In use system memory (driver)"=0,"Tiler Utilization %"=30,"Renderer Utilization %"=30,"Device Utilization %"=31,"SplitSceneCount"=0}
    }"#;

    const DISKS: &str = r#"
      "Statistics" = {"Operations (Write)"=0,"Bytes (Read)"=0,"Errors (Write)"=0,"Bytes (Write)"=0}
      "Statistics" = {"Operations (Write)"=21650100,"Bytes (Read)"=776936284160,"Bytes (Write)"=508518453248,"Operations (Read)"=35821099}
      "Statistics" = {"Bytes (Read)"=29943200768,"Bytes (Write)"=0}"#;

    fn battery_text(charging: &str, external: &str, to_full: u64, to_empty: u64) -> String {
        format!(
            r#"+-o AppleSmartBattery  <class AppleSmartBattery>
    {{
      "CurrentCapacity" = 84
      "BatteryData" = {{"MaxCapacity"=7000,"CycleCount"=317}}
      "AvgTimeToFull" = {to_full}
      "ExternalConnected" = {external}
      "MaxCapacity" = 100
      "AvgTimeToEmpty" = {to_empty}
      "IsCharging" = {charging}
    }}"#
        )
    }

    #[test]
    fn reads_the_gpu() {
        assert_eq!(gpu(GPU), Some(31));
        assert_eq!(gpu(""), None);
    }

    #[test]
    fn adds_up_every_disk() {
        assert_eq!(disk_bytes(DISKS), Some((806_879_484_928, 508_518_453_248)));
        assert_eq!(disk_bytes(""), None);
    }

    #[test]
    fn reads_memory_pressure() {
        assert_eq!(pressure("1\n"), Some(Pressure::Normal));
        assert_eq!(pressure("2"), Some(Pressure::Warn));
        assert_eq!(pressure("4"), Some(Pressure::Critical));
        assert_eq!(pressure(""), None);
    }

    #[test]
    fn reads_the_battery_charging_on_battery_and_full() {
        let charging = battery(&battery_text("Yes", "Yes", 90, 65_535)).expect("a battery");
        assert_eq!(charging, Battery { percent: 84, charging: true, on_power: true, minutes: Some(90) });
        let draining = battery(&battery_text("No", "No", 65_535, 312)).expect("a battery");
        assert_eq!(draining, Battery { percent: 84, charging: false, on_power: false, minutes: Some(312) });
        let unknown = battery(&battery_text("No", "No", 65_535, 65_535)).expect("a battery");
        assert_eq!(unknown.minutes, None);
        let plugged = battery(&battery_text("No", "Yes", 65_535, 65_535)).expect("a battery");
        assert_eq!(plugged, Battery { percent: 84, charging: false, on_power: true, minutes: None });
        assert_eq!(battery(""), None);
    }
}
