//! The models an agent can be started on, for an automation's Model: each agent's own list with
//! versions, newest first, in its families. Claude Code prints no list, so its models are written
//! down here, by the full ids its `--model` takes (each tried with `claude -p --model`); Codex
//! keeps its list in `models_cache.json` in its home, older models included; Antigravity prints
//! its list with `agy models`. Starting on one is `Agent::start_on`.

use serde_json::Value;

use super::Agent;

/// A model an agent can start on: what its `--model` takes, its name and version as people know
/// it ("Opus 5.5"), and the family it's listed under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub family: String,
}

impl Model {
    fn new(id: &str, name: &str, family: &str) -> Self {
        Self { id: id.to_owned(), name: name.to_owned(), family: family.to_owned() }
    }
}

/// Claude Code's models that its `--model` still runs, by family, newest first. Older ids it
/// remaps to the newest (Opus 4.1) or has retired (Sonnet 4.5) aren't listed: they wouldn't run as
/// themselves. A new model is added here when Claude Code ships it.
const CLAUDE: [(&str, &str, &str); 14] = [
    ("claude-opus-5-5", "Opus 5.5", "Opus"),
    ("claude-opus-5", "Opus 5", "Opus"),
    ("claude-opus-4-8", "Opus 4.8", "Opus"),
    ("claude-opus-4-7", "Opus 4.7", "Opus"),
    ("claude-opus-4-6", "Opus 4.6", "Opus"),
    ("claude-opus-4-5", "Opus 4.5", "Opus"),
    ("claude-sonnet-5-5", "Sonnet 5.5", "Sonnet"),
    ("claude-sonnet-5", "Sonnet 5", "Sonnet"),
    ("claude-sonnet-4-6", "Sonnet 4.6", "Sonnet"),
    ("claude-haiku-5-5", "Haiku 5.5", "Haiku"),
    ("claude-haiku-4-5", "Haiku 4.5", "Haiku"),
    ("claude-fable-5-2", "Fable 5.2", "Fable"),
    ("claude-fable-5-1", "Fable 5.1", "Fable"),
    ("claude-fable-5", "Fable 5", "Fable"),
];

/// Claude Code's models, by family, newest first.
#[must_use]
pub fn claude() -> Vec<Model> {
    CLAUDE.iter().map(|(id, name, family)| Model::new(id, name, family)).collect()
}

/// A version's numbers, to sort by: "6.2" is [6, 2].
fn numbers(version: &str) -> Vec<u32> {
    version.split('.').map_while(|part| part.parse().ok()).collect()
}

/// Codex's models, from the `models_cache.json` it keeps in its home: those its picker lists, and
/// the older ones it keeps hidden there that have a newer model to move to but still run. By
/// family (Astra, Sol, …, as its picker orders them), newest first. Its own hidden helpers (a
/// review model, a reserve) aren't listed. Nothing when the file can't be read.
#[must_use]
pub fn codex(cache: &str) -> Vec<Model> {
    let Ok(cache) = serde_json::from_str::<Value>(cache) else { return Vec::new() };
    let Some(models) = cache.get("models").and_then(Value::as_array) else { return Vec::new() };
    let mut listed: Vec<(i64, Vec<u32>, Model)> = models
        .iter()
        .filter(|model| {
            let shown = model.get("visibility").and_then(Value::as_str).is_none_or(|shown| shown == "list");
            let older = model.get("upgrade").is_some_and(|upgrade| !upgrade.is_null());
            shown || older
        })
        .filter_map(|model| {
            let id = model.get("slug").and_then(Value::as_str)?;
            let name = model.get("display_name").and_then(Value::as_str).unwrap_or(id);
            let order = model.get("priority").and_then(Value::as_i64).unwrap_or(i64::MAX);
            // `gpt-6.2-sol`: its version, then its family.
            let mut parts = id.splitn(3, '-').skip(1);
            let version = parts.next().map(numbers).unwrap_or_default();
            let family = parts.next().map_or_else(String::new, capitalised);
            Some((order, version, Model { id: id.to_owned(), name: name.to_owned(), family }))
        })
        .collect();
    // Families in the order the picker first shows them; in each, the newest first.
    listed.sort_by_key(|(order, ..)| *order);
    let families: Vec<String> = listed.iter().fold(Vec::new(), |mut seen, (_, _, model)| {
        if !seen.contains(&model.family) {
            seen.push(model.family.clone());
        }
        seen
    });
    listed.sort_by(|(order_a, version_a, a), (order_b, version_b, b)| {
        let place = |family: &str| families.iter().position(|known| known == family);
        place(&a.family).cmp(&place(&b.family)).then(version_b.cmp(version_a)).then(order_a.cmp(order_b))
    });
    listed.into_iter().map(|(_, _, model)| model).collect()
}

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Antigravity's models, from what `agy models` prints: a line each, its id, a tab and its name
/// ("Gemini Helium (High)"), each under its family (the name before its effort), in its order.
/// Lines without a tab (`Fetching available models...`) aren't models.
#[must_use]
pub fn antigravity(listing: &str) -> Vec<Model> {
    let listed: Vec<Model> = listing
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            if id.is_empty() || id.contains(' ') {
                return None;
            }
            let name = if name.is_empty() { id } else { name };
            let family = name.split_once(" (").map_or(name, |(family, _)| family);
            Some(Model::new(id, name, family))
        })
        .collect();
    // Each family's models together, the families in the order they're printed.
    let mut families: Vec<&str> = Vec::new();
    for model in &listed {
        if !families.contains(&model.family.as_str()) {
            families.push(&model.family);
        }
    }
    families.iter().flat_map(|family| listed.iter().filter(move |model| model.family == *family).cloned()).collect()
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

    fn names(models: &[Model]) -> Vec<&str> {
        models.iter().map(|model| model.name.as_str()).collect()
    }

    #[test]
    fn every_agent_starts_on_a_chosen_model_before_its_first_message() {
        let cases = [
            (Agent::Claude, "claude-opus-4-8", "claude --model 'claude-opus-4-8' 'tidy up'"),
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
    fn claude_codes_models_are_full_ids_with_versions_newest_first_in_each_family() {
        let models = claude();
        assert!(models.iter().all(|model| model.id.starts_with("claude-") && model.name.contains(char::is_numeric)));
        let opus: Vec<&str> =
            models.iter().filter(|model| model.family == "Opus").map(|model| model.name.as_str()).collect();
        assert_eq!(opus, ["Opus 5.5", "Opus 5", "Opus 4.8", "Opus 4.7", "Opus 4.6", "Opus 4.5"]);
        assert_eq!(names(&models[..1]), ["Opus 5.5"]);
        // A family's models stay together.
        let families: Vec<&str> = models.iter().map(|model| model.family.as_str()).collect();
        let mut seen: Vec<&str> = families.clone();
        seen.dedup();
        assert_eq!(seen, ["Opus", "Sonnet", "Haiku", "Fable"]);
    }

    #[test]
    fn reads_codexs_models_by_family_newest_first_with_older_ones_it_still_runs() {
        let cache = r#"{"fetched_at": "2026-12-19", "models": [
            {"slug": "gpt-6.2-sol", "display_name": "GPT-6.2-Sol", "visibility": "list", "priority": 3},
            {"slug": "gpt-6.3-astra", "display_name": "GPT-6.3-Astra", "visibility": "list", "priority": 1},
            {"slug": "gpt-6-astra", "display_name": "GPT-6-Astra", "visibility": "list", "priority": 7},
            {"slug": "gpt-5.6-sol", "display_name": "GPT-5.6-Sol", "visibility": "hide", "priority": 10,
             "upgrade": {"model": "gpt-6.2-sol"}},
            {"slug": "codex-auto-review", "display_name": "Review", "visibility": "hide", "priority": 2, "upgrade": null},
            {"display_name": "No slug"}
        ]}"#;
        let models = codex(cache);
        assert_eq!(names(&models), ["GPT-6.3-Astra", "GPT-6-Astra", "GPT-6.2-Sol", "GPT-5.6-Sol"]);
        assert_eq!(models[2].family, "Sol");
        assert_eq!(codex("not json"), []);
        assert_eq!(codex("{}"), []);
    }

    #[test]
    fn reads_antigravitys_listing_by_family() {
        let listing = "Fetching available models...\ngemini-helium-high\tGemini Helium (High)\ngemini-4-hydrogen-high\tGemini Hydrogen (High)\ngemini-helium-low\tGemini Helium (Low)\n\n";
        let models = antigravity(listing);
        assert_eq!(names(&models), ["Gemini Helium (High)", "Gemini Helium (Low)", "Gemini Hydrogen (High)"]);
        assert_eq!(models[2], Model::new("gemini-4-hydrogen-high", "Gemini Hydrogen (High)", "Gemini Hydrogen"));
    }

    #[test]
    fn names_a_model_the_list_has_lost_by_its_id() {
        assert_eq!(name_of(&claude(), "claude-opus-5-5"), "Opus 5.5");
        assert_eq!(name_of(&claude(), "opus"), "opus");
    }
}
