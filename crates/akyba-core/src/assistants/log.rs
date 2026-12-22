//! What each run cost: one line per run in `log/runs.jsonl` from the agent's own figures, and the
//! totals a settings view shows (today's and this week's tokens, by kind of run).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::engine::{RunKind, Usage};
use super::home::{append_line, read_lines};

/// One run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub kind: RunKind,
    pub agent: crate::agents::Agent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub started: i64,
    pub ended: i64,
    pub usage: Usage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// # Errors
/// When the log can't be written.
pub fn note(path: &Path, record: &Record) -> std::io::Result<()> {
    append_line(path, record)
}

/// When a run last began, Unix seconds; 0 when none did.
#[must_use]
pub fn last(path: &Path) -> i64 {
    read_lines::<Record>(path).last().map_or(0, |record| record.started)
}

/// Tokens by kind of run, for the runs that started at or after `since`.
#[must_use]
pub fn totals(path: &Path, since: i64) -> BTreeMap<String, Usage> {
    let mut totals: BTreeMap<String, Usage> = BTreeMap::new();
    for record in read_lines::<Record>(path).into_iter().filter(|record| record.started >= since) {
        let kind = serde_json::to_value(record.kind)
            .ok()
            .and_then(|kind| kind.as_str().map(str::to_owned))
            .unwrap_or_default();
        let total = totals.entry(kind).or_default();
        total.input += record.usage.input;
        total.cached += record.usage.cached;
        total.output += record.usage.output;
        total.runs += 1;
        total.cost_usd = match (total.cost_usd, record.usage.cost_usd) {
            (None, None) => None,
            (one, two) => Some(one.unwrap_or(0.) + two.unwrap_or(0.)),
        };
    }
    totals
}
