//! Akyba's status line in Claude Code: printing it (`akyba status-line`, which Claude Code runs
//! after each message) and turning it on and off in Claude Code's own settings.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use akyba_core::channel::Channel;
use akyba_core::grid::status_line;
use serde_json::Value;

/// The argument Claude Code runs Akyba with to get the status line.
pub const ARGUMENT: &str = "status-line";

/// Reads Claude Code's session state from stdin and prints the status line. Runs without a window.
pub fn print() {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let input: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let steps = input
        .get("transcript_path")
        .and_then(Value::as_str)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|transcript| status_line::steps_in_transcript(&transcript));
    // This session's part of the plan's session, as Akyba last worked it out; outside Akyba there's
    // no such file and the line goes without.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let here = input.get("session_id").and_then(Value::as_str).and_then(|session| {
        let file = std::fs::read_to_string(shares_path()?).ok()?;
        status_line::share_of(&file, session, i64::try_from(now).unwrap_or(i64::MAX))
    });
    print!("{}", status_line::line(&input, steps.as_ref(), here.as_deref()));
    // What's kept is the released app's (`kept_dir`), which Akyba Test never writes.
    if !Channel::current().is_test() {
        remember_plan_limits(&input, now);
        remember_status(&input, now);
    }
}

/// Where the status line Claude Code runs keeps what it was handed. Claude Code has one, set by the
/// released app and run in Akyba Test's panes too, so Akyba Test reads it in that app's folder.
fn kept_dir() -> Option<PathBuf> {
    match std::env::var_os("AKYBA_USER_DATA") {
        Some(_) => crate::settings::data_dir(),
        None => crate::settings::released_dir().or_else(crate::settings::data_dir),
    }
}

/// Where each session's model and context are kept for the phone, one file a session.
pub fn statuses_dir() -> Option<PathBuf> {
    kept_dir().map(|dir| dir.join("statuses"))
}

/// How long a session's kept status stays when nothing writes it again.
const STATUS_KEPT_FOR: u64 = 7 * 24 * 60 * 60;

/// Keeps this session's model and context, which the phone shows beside its conversation; a new
/// session's first clears those not written for a week.
fn remember_status(input: &Value, now: u64) {
    let (Some((session, record)), Some(dir)) = (akyba_core::phone::status::record(input, now), statuses_dir()) else {
        return;
    };
    let file = dir.join(format!("{session}.json"));
    if !file.exists() {
        let _ = std::fs::create_dir_all(&dir);
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok());
            if old.is_some_and(|age| age.as_secs() > STATUS_KEPT_FOR) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let _ = std::fs::write(file, record.to_string());
}

/// How long the limits a status line was handed stand in for asking Claude Code: a session that
/// is working draws its line far more often than this.
const PLAN_LIMITS_FRESH_FOR: u64 = 10 * 60;

/// Where an account's are kept: the main one's, or with its `folder` (`CLAUDE_CONFIG_DIR`) an added
/// one's, which runs this same status line when it shares the main one's settings.
fn plan_limits_path(folder: Option<&Path>) -> Option<PathBuf> {
    let name = match folder.and_then(Path::file_name) {
        Some(folder) => format!("plan-limits-{}.json", folder.to_string_lossy()),
        None => "plan-limits.json".to_owned(),
    };
    kept_dir().map(|dir| dir.join(name))
}

/// Keeps the plan's limits this session was handed, with when, for the usage card: they cost
/// Anthropic no request, where asking Claude Code for them does, and is refused when done too
/// often. Every session on the account writes here, an idle one with its last reply's figures, so
/// what it hands on is merged with what's kept rather than written over it.
fn remember_plan_limits(input: &Value, now: u64) {
    let handed = status_line::plan_limits(input);
    if handed.is_empty() {
        return;
    }
    let folder = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from);
    let main = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude"));
    let Some(path) = plan_limits_path(folder.as_deref().filter(|folder| Some(*folder) != main.as_deref())) else {
        return;
    };
    let kept = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .map(|saved| status_line::plan_limits(&saved))
        .unwrap_or_default();
    let limits = akyba_core::agents::usage::merged(&kept, &handed, i64::try_from(now).unwrap_or(i64::MAX));
    let saved = serde_json::json!({ "at": now, "rate_limits": status_line::rate_limits(&limits) });
    // Written whole to a neighbour first: several sessions' lines are drawn at once.
    let partial = path.with_extension(format!("json.{}", std::process::id()));
    if std::fs::write(&partial, saved.to_string()).is_ok() {
        let _ = std::fs::rename(&partial, &path);
    }
}

/// The plan's limits a status line was handed in the last few minutes, if any was, and when: the main
/// account's, or those of the added one in `folder`.
pub fn recent_plan_limits(folder: Option<&Path>, now: u64) -> Option<(Vec<akyba_core::agents::usage::Limit>, i64)> {
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(plan_limits_path(folder)?).ok()?).ok()?;
    let at = saved.get("at")?.as_u64()?;
    let limits = status_line::plan_limits(&saved);
    let recent = now.saturating_sub(at) < PLAN_LIMITS_FRESH_FOR && !limits.is_empty();
    recent.then(|| (limits, i64::try_from(at).unwrap_or(0)))
}

/// Where Akyba keeps each session's share of the plan's session, for the status line.
pub fn shares_path() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("session-shares.json"))
}

/// Claude Code's user settings: `~/.claude/settings.json`, or under `CLAUDE_CONFIG_DIR`.
fn claude_settings_file() -> Option<PathBuf> {
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))?;
    Some(dir.join("settings.json"))
}

/// Where the status line Akyba replaced waits to be put back.
fn previous_file() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("previous-status-line.json"))
}

fn read_claude_settings() -> Value {
    claude_settings_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()))
}

/// Whether Claude Code shows Akyba's status line.
pub fn is_installed() -> bool {
    status_line::installed(&read_claude_settings())
}

/// Turns Akyba's status line on (keeping the one it replaces) or off (putting that one back).
/// Not for Akyba Test: Claude Code's settings are one for the Mac, and what the released app replaced
/// is known only to it.
pub fn set_installed(on: bool) -> Result<(), String> {
    if Channel::current().is_test() {
        return Err("Turn it on or off in Akyba.".to_owned());
    }
    let file = claude_settings_file().ok_or("Couldn't find Claude Code's settings.")?;
    let previous_file = previous_file().ok_or("Couldn't find Akyba's settings folder.")?;
    let mut settings = read_claude_settings();
    if on == status_line::installed(&settings) {
        return Ok(());
    }
    if on {
        let command = own_command()?;
        let previous = status_line::install(&mut settings, &command);
        if let Some(dir) = previous_file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&previous_file, previous.to_string()).map_err(|error| error.to_string())?;
    } else {
        let previous = std::fs::read_to_string(&previous_file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null);
        status_line::uninstall(&mut settings, previous);
        let _ = std::fs::remove_file(&previous_file);
    }
    write_claude_settings(&file, &settings)
}

/// The command Claude Code runs for this copy of Akyba's status line.
fn own_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(format!("'{}' {ARGUMENT}", exe.display().to_string().replace('\'', "'\\''")))
}

fn write_claude_settings(file: &std::path::Path, settings: &Value) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    // Written whole to a neighbour first, so Claude Code never reads half a file.
    let partial = file.with_extension("json.akyba");
    std::fs::write(&partial, text + "\n").map_err(|error| error.to_string())?;
    std::fs::rename(&partial, file).map_err(|error| error.to_string())
}

/// Points an installed status line at this copy: one left by Akyba (as Akyba was called), or by a
/// copy since moved, would run a program that isn't there.
pub fn point_here() {
    let (Some(file), Ok(command)) = (claude_settings_file(), own_command()) else { return };
    let mut settings = read_claude_settings();
    if status_line::repoint(&mut settings, &command) {
        let _ = write_claude_settings(&file, &settings);
    }
}
