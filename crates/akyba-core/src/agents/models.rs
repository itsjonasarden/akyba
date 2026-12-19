//! The models an agent can be started on, for an automation's Model: each agent's own list, read
//! the way that agent gives it. Claude Code takes its aliases, which always mean the newest of each
//! family; Codex keeps the list it shows in `/model` in `models_cache.json` in its home; Antigravity
//! prints its list with `agy models`. Starting on one is `Agent::start_on`.

use serde_json::Value;

use super::Agent;

/// A model an agent can start on: what its `--model` takes, and its name as people know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

impl Model {
    fn new(id: &str, name: &str) -> Self {
        Self { id: id.to_owned(), name: name.to_owned() }
    }
}

/// Claude Code's models, by the aliases its `--model` takes: each is the newest of its family, so
/// the list never goes stale.
#[must_use]
pub fn claude() -> Vec<Model> {
    vec![
        Model::new("fable", "Fable"),
        Model::new("opus", "Opus"),
        Model::new("sonnet", "Sonnet"),
        Model::new("haiku", "Haiku"),
    ]
}

/// Codex's models, from the `models_cache.json` it keeps in its home: those its own picker lists,
/// in its order. Nothing when the file can't be read.
#[must_use]
pub fn codex(cache: &str) -> Vec<Model> {
    let Ok(cache) = serde_json::from_str::<Value>(cache) else { return Vec::new() };
    let Some(models) = cache.get("models").and_then(Value::as_array) else { return Vec::new() };
    let mut listed: Vec<(i64, Model)> = models
        .iter()
        .filter(|model| model.get("visibility").and_then(Value::as_str).is_none_or(|shown| shown == "list"))
        .filter_map(|model| {
            let id = model.get("slug").and_then(Value::as_str)?;
            let name = model.get("display_name").and_then(Value::as_str).unwrap_or(id);
            let order = model.get("priority").and_then(Value::as_i64).unwrap_or(i64::MAX);
            Some((order, Model::new(id, name)))
        })
        .collect();
    listed.sort_by_key(|(order, _)| *order);
    listed.into_iter().map(|(_, model)| model).collect()
}

/// Antigravity's models, from what `agy models` prints: a line each, its id, a tab and its name.
/// Lines without a tab (`Fetching available models...`) aren't models.
#[must_use]
pub fn antigravity(listing: &str) -> Vec<Model> {
    listing
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            (!id.is_empty() && !id.contains(' ')).then(|| Model::new(id, if name.is_empty() { id } else { name }))
        })
        .collect()
}

/// Where Codex keeps its list of models: `models_cache.json` in its home.
#[must_use]
pub fn codex_cache() -> Option<std::path::PathBuf> {
    Agent::Codex.home().map(|home| home.join("models_cache.json"))
}

/// The name of `id` among `models`, or the id itself when the list doesn't have it (a model saved
/// before the agent dropped it, or a list not read yet), so a choice is never shown blank.
#[must_use]
pub fn name_of(models: &[Model], id: &str) -> String {
    models.iter().find(|model| model.id == id).map_or_else(|| id.to_owned(), |model| model.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(text: &str) -> String {
        format!("'{text}'")
    }

    #[test]
    fn every_agent_starts_on_a_chosen_model_before_its_first_message() {
        let cases = [
            (Agent::Claude, "opus", "claude --model 'opus' 'tidy up'"),
            (Agent::Codex, "gpt-6.2-sol", "codex --model 'gpt-6.2-sol' 'tidy up'"),
            (Agent::Antigravity, "gemini-helium-high", "agy --model 'gemini-helium-high' -i 'tidy up'"),
        ];
        for (agent, model, command) in cases {
            assert_eq!(agent.start_on(Some(model), Some("tidy up"), quote), command, "{}", agent.name());
        }
    }

    #[test]
    fn the_agents_default_adds_no_flag() {
        for agent in Agent::ALL {
            let plain = agent.start(Some("tidy up"), quote);
            assert_eq!(agent.start_on(None, Some("tidy up"), quote), plain);
            assert_eq!(agent.start_on(Some("  "), Some("tidy up"), quote), plain);
            assert!(!plain.contains("--model"));
        }
        assert_eq!(Agent::Antigravity.start(Some("tidy up"), quote), "agy -i 'tidy up'");
        assert_eq!(Agent::Codex.start_on(Some("gpt-6.2-sol"), None, quote), "codex --model 'gpt-6.2-sol'");
    }

    #[test]
    fn claude_codes_models_are_its_aliases() {
        let ids: Vec<String> = claude().into_iter().map(|model| model.id).collect();
        assert_eq!(ids, ["fable", "opus", "sonnet", "haiku"]);
    }

    #[test]
    fn reads_codexs_models_in_its_order_without_hidden_ones() {
        let cache = r#"{"fetched_at": "2026-12-19", "models": [
            {"slug": "gpt-6.2-sol", "display_name": "GPT-6.2-Sol", "visibility": "list", "priority": 3},
            {"slug": "gpt-6.3-astra", "display_name": "GPT-6.3-Astra", "visibility": "list", "priority": 1},
            {"slug": "codex-auto-review", "display_name": "Review", "visibility": "hide", "priority": 2},
            {"display_name": "No slug"}
        ]}"#;
        assert_eq!(
            codex(cache),
            [Model::new("gpt-6.3-astra", "GPT-6.3-Astra"), Model::new("gpt-6.2-sol", "GPT-6.2-Sol")]
        );
        assert_eq!(codex("not json"), []);
        assert_eq!(codex("{}"), []);
    }

    #[test]
    fn reads_antigravitys_listing() {
        let listing = "Fetching available models...\ngemini-helium-high\tGemini Helium (High)\ngemini-helium-low\tGemini Helium (Low)\n\n";
        assert_eq!(
            antigravity(listing),
            [
                Model::new("gemini-helium-high", "Gemini Helium (High)"),
                Model::new("gemini-helium-low", "Gemini Helium (Low)")
            ]
        );
    }

    #[test]
    fn names_a_model_the_list_has_lost_by_its_id() {
        assert_eq!(name_of(&claude(), "opus"), "Opus");
        assert_eq!(name_of(&claude(), "claude-legacy-1"), "claude-legacy-1");
    }
}
