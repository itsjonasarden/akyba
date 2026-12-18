//! How much of the Antigravity plan's limits is used: `agy usage --json`, the same as its own
//! `/usage`. It starts no session and spends nothing. Only the quota is read; nothing else it says
//! about the account is kept.

use std::process::Command;

use serde_json::Value;

use crate::agents::usage::Limit;

/// Asks Antigravity for the plan's limits. `None` when `agy` isn't there, isn't signed in to a
/// plan with limits, or doesn't answer.
pub fn read(path_env: &str) -> Option<Vec<Limit>> {
    let output = Command::new("agy")
        .args(["usage", "--json"])
        .env("PATH", path_env)
        .current_dir(std::env::temp_dir())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0);
    limits(&serde_json::from_slice(&output.stdout).ok()?, now)
}

/// The limits in `agy usage --json`'s answer: each quota bucket by its window (`Week`), named
/// after its model group too when there are several; how much is used is what doesn't remain.
#[must_use]
pub fn limits(answer: &Value, now: i64) -> Option<Vec<Limit>> {
    let groups = answer.pointer("/command/data/groups")?.as_array()?;
    let several = groups.len() > 1;
    let mut limits = Vec::new();
    for group in groups {
        let name = group.get("name").and_then(Value::as_str).unwrap_or_default().trim_end_matches(" Models");
        for bucket in group.get("buckets").and_then(Value::as_array).into_iter().flatten() {
            let Some(remaining) = bucket.get("remaining_fraction").and_then(Value::as_f64) else { continue };
            let window = match bucket.get("window").and_then(Value::as_str) {
                Some("weekly") => "Week",
                Some("daily") => "Day",
                Some("monthly") => "Month",
                _ => bucket.get("name").and_then(Value::as_str).unwrap_or("Limit"),
            };
            let label = if several && !name.is_empty() { format!("{window} · {name}") } else { window.to_owned() };
            let resets_at = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(crate::agents::session_usage::iso_to_unix)
                .or_else(|| bucket.get("reset_in_seconds").and_then(Value::as_i64).map(|seconds| now + seconds));
            limits.push(Limit { label, percent: ((1.0 - remaining) * 100.0).clamp(0.0, 100.0), resets_at });
        }
    }
    (!limits.is_empty()).then_some(limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_quota_by_its_window() {
        let answer = serde_json::json!({ "command": { "data": { "groups": [
            { "name": "Gemini Models", "buckets": [
                { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.75, "reset_time": "2026-12-20T09:42:14Z" }
            ] }
        ] } } });
        let limits = limits(&answer, 0).expect("limits");
        assert_eq!(limits.len(), 1);
        assert_eq!(limits[0].label, "Week");
        assert!((limits[0].percent - 25.0).abs() < 0.01);
        assert!(limits[0].resets_at.is_some());
        let two = serde_json::json!({ "command": { "data": { "groups": [
            { "name": "Gemini Models", "buckets": [{ "window": "weekly", "remaining_fraction": 1.0 }] },
            { "name": "Claude Models", "buckets": [{ "window": "daily", "remaining_fraction": 0.5, "reset_in_seconds": 60 }] }
        ] } } });
        let labels: Vec<String> = limits_of(&two).into_iter().map(|limit| limit.label).collect();
        assert_eq!(labels, ["Week · Gemini", "Day · Claude"]);
        assert_eq!(super::limits(&serde_json::json!({}), 0), None);
    }

    fn limits_of(answer: &Value) -> Vec<Limit> {
        limits(answer, 100).unwrap_or_default()
    }
}
