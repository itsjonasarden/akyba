//! The model a pane's agent runs and how full its context is, as Claude Code's status line shows
//! them: Akyba's status line keeps what Claude Code hands it for each session, and the transcript's
//! last answer names the model when that's all there is.

use serde_json::Value;

/// What the phone shows beside a conversation: `Opus 5.5 · 10%`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    pub model: Option<String>,
    /// Used, in percent.
    pub context: Option<u8>,
}

/// A model's id as people say it: `claude-opus-5-5` → `Opus 5.5`, `claude-sonnet-4-5-20250929` →
/// `Sonnet 4.5`. An id in another shape stays as it is.
pub fn display_name(model: &str) -> String {
    let bare = model.split('[').next().unwrap_or(model);
    let Some(rest) = bare.strip_prefix("claude-") else { return model.to_owned() };
    let mut parts = rest.split('-');
    let Some(family) = parts
        .next()
        .filter(|family| family.chars().all(|character| character.is_ascii_alphabetic()) && !family.is_empty())
    else {
        return model.to_owned();
    };
    let version: Vec<&str> = parts
        .take_while(|part| {
            part.len() < 8 && !part.is_empty() && part.chars().all(|character| character.is_ascii_digit())
        })
        .collect();
    let mut name: String = family[..1].to_ascii_uppercase() + &family[1..];
    if !version.is_empty() {
        name.push(' ');
        name.push_str(&version.join("."));
    }
    name
}

/// The context used, from Claude Code's status line input, in whole percent.
fn context_of(input: &Value) -> Option<u8> {
    let used = input.pointer("/context_window/used_percentage")?.as_f64()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0–100 first")]
    used.is_finite().then(|| used.clamp(0.0, 100.0).round() as u8)
}

/// What a status line keeps for its session, from Claude Code's input: the session's id and the
/// record (`{"at","model","context"}`), or `None` without a session.
pub fn record(input: &Value, now: u64) -> Option<(String, Value)> {
    let session = input.get("session_id")?.as_str()?;
    let safe = !session.is_empty()
        && session.chars().all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '_');
    if !safe {
        return None;
    }
    let model = input.pointer("/model/display_name").and_then(Value::as_str);
    Some((session.to_owned(), serde_json::json!({ "at": now, "model": model, "context": context_of(input) })))
}

/// A kept record's status.
pub fn read(text: &str) -> Option<Status> {
    let record: Value = serde_json::from_str(text).ok()?;
    let model = record.get("model").and_then(Value::as_str).map(str::to_owned);
    let context = record.get("context").and_then(Value::as_u64).and_then(|used| u8::try_from(used.min(100)).ok());
    Some(Status { model, context })
}

/// The model that answered last in a transcript's lines (its end is enough), skipping Claude
/// Code's own `<synthetic>` notes.
pub fn last_model(text: &str) -> Option<String> {
    text.lines().rev().filter(|line| line.contains("\"model\"")).find_map(|line| {
        let entry: Value = serde_json::from_str(line).ok()?;
        // Claude Code names it on each answer, Codex on each turn it starts, Antigravity on each step.
        let model = match entry.get("type")?.as_str()? {
            "assistant" => entry.pointer("/message/model")?,
            "turn_context" => entry.pointer("/payload/model")?,
            "PLANNER_RESPONSE" => entry.get("model")?,
            _ => return None,
        }
        .as_str()?;
        (!model.starts_with('<')).then(|| model.to_owned())
    })
}

/// The status a pane shows: what the status line kept, else the transcript's model with no
/// context.
pub fn status(kept: Option<Status>, transcript_model: Option<&str>) -> Status {
    match kept {
        Some(kept) if kept.model.is_some() => kept,
        Some(kept) => Status { model: transcript_model.map(display_name), context: kept.context },
        None => Status { model: transcript_model.map(display_name), context: None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_names_its_model_on_each_turn() {
        let rollout = "{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-6.1-sol\"}}\n{\"type\":\"turn_context\",\"payload\":{\"model\":\"gpt-6.2-sol\"}}\n{\"type\":\"response_item\",\"payload\":{\"type\":\"message\"}}";
        assert_eq!(last_model(rollout).as_deref(), Some("gpt-6.2-sol"));
    }

    #[test]
    fn models_are_named_as_people_say_them() {
        assert_eq!(display_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(display_name("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(display_name("claude-haiku-5-5[1m]"), "Haiku 5.5");
        assert_eq!(display_name("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(display_name("gpt-5"), "gpt-5");
        assert_eq!(display_name("claude-3-5-sonnet-20241022"), "claude-3-5-sonnet-20241022");
    }

    #[test]
    fn a_status_line_keeps_its_sessions_model_and_context() {
        let input = serde_json::json!({
            "session_id": "s-made-up",
            "model": { "id": "claude-opus-5-5", "display_name": "Opus 5.5" },
            "context_window": { "used_percentage": 9.6 }
        });
        let (session, kept) = record(&input, 100).expect("a session");
        assert_eq!(session, "s-made-up");
        assert_eq!(read(&kept.to_string()), Some(Status { model: Some("Opus 5.5".into()), context: Some(10) }));
        assert_eq!(record(&serde_json::json!({ "session_id": "../x" }), 1), None);
        assert_eq!(record(&serde_json::json!({}), 1), None);
    }

    #[test]
    fn the_last_answers_model_is_found_from_the_end() {
        let transcript = concat!(
            r#"{"type":"assistant","message":{"model":"claude-sonnet-4-5","content":[]}}"#,
            "\n",
            r#"{"type":"assistant","message":{"model":"claude-opus-5-5","content":[]}}"#,
            "\n",
            r#"{"type":"assistant","message":{"model":"<synthetic>","content":[]}}"#,
            "\n",
            r#"{"type":"user","message":{"content":"half a line"#
        );
        assert_eq!(last_model(transcript).as_deref(), Some("claude-opus-5-5"));
        assert_eq!(last_model(""), None);
    }

    #[test]
    fn the_transcripts_model_stands_in() {
        assert_eq!(status(None, Some("claude-opus-5-5")), Status { model: Some("Opus 5.5".into()), context: None });
        let kept = Status { model: Some("Sonnet 4.5".into()), context: Some(40) };
        assert_eq!(status(Some(kept.clone()), Some("claude-opus-5-5")), kept);
        assert_eq!(status(None, None), Status::default());
    }
}
