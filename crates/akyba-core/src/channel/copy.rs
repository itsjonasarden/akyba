//! Akyba Test's first start: a copy of the released app's settings and repositories, so a day in it
//! is like any other. The released app's folder is only read.
//!
//! What would act twice, or belongs to one app, stays behind: panes and their sessions (two apps
//! resuming one session would both write it), automations and assistants (each would run in both),
//! paired devices, and trackers' tokens, which are never read. Accounts are used where they are: an
//! agent finds an account's login by its folder's path (Claude Code names the Keychain item after
//! it), and a copied login would sign the other copy out when either renews it.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::onboarding::{self, SETTINGS_FILE};

/// What there is to copy, for the offer to say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    /// How many recent repositories.
    pub repositories: usize,
    /// The added accounts' names.
    pub accounts: Vec<String>,
}

/// What the released app's folder `released` has to copy; none when it was never used here.
#[must_use]
pub fn offer(released: &Path) -> Option<Offer> {
    let settings = read(released).ok()?;
    let list = |key: &str| settings.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    let names =
        list("accounts").iter().filter_map(|account| account.get("name")?.as_str().map(str::to_owned)).collect();
    Some(Offer { repositories: list("recent_projects").len(), accounts: names })
}

/// Writes the copy into the test app's folder `own`. The settings there are replaced whole.
///
/// # Errors
/// In words, when the released app's settings can't be read or the copy can't be written.
pub fn copy(released: &Path, own: &Path) -> Result<(), String> {
    if own.starts_with(released) || released.starts_with(own) {
        return Err("Akyba Test has no folder of its own to copy into.".to_owned());
    }
    let settings = for_test(read(released)?, &released.join("accounts"));
    let failed = |error: std::io::Error| format!("The copy couldn't be saved: {error}");
    let text = serde_json::to_string_pretty(&settings).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(own).map_err(failed)?;
    // Whole, to a neighbour first: half a file would read as no settings at all.
    let partial = own.join("settings.json.new");
    std::fs::write(&partial, text).map_err(failed)?;
    std::fs::rename(&partial, own.join(SETTINGS_FILE)).map_err(failed)
}

fn read(released: &Path) -> Result<Map<String, Value>, String> {
    let text = std::fs::read_to_string(released.join(SETTINGS_FILE))
        .map_err(|error| format!("Akyba's settings couldn't be read: {error}"))?;
    serde_json::from_str(&text).map_err(|error| format!("Akyba's settings couldn't be read: {error}"))
}

/// The released app's settings as the test app starts with them; its accounts are in `accounts`.
fn for_test(mut settings: Map<String, Value>, accounts: &Path) -> Map<String, Value> {
    // Only GitHub signs in outside Akyba (with `gh`); the others' tokens stay where they are.
    let github = |value: &Value| value == "github";
    let kept = match (settings.get("trackers").and_then(Value::as_array), settings.get("tracker")) {
        (Some(several), _) => several.iter().any(github),
        (None, one) => one.is_some_and(github),
    };
    for key in ["tracker", "setup_open", "assistant_shown", "assistant_spot"] {
        settings.remove(key);
    }
    settings.insert("trackers".into(), if kept { json!(["github"]) } else { json!([]) });
    // Each app asks for these itself: one Mac opening two at login, or phones finding both, is a choice.
    settings.insert("open_at_login".into(), json!(false));
    settings.insert("phone".into(), json!(false));
    settings.insert("onboarding_seen".into(), json!(onboarding::VERSION));
    for account in settings.get_mut("accounts").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(account) = account.as_object_mut() {
            account.insert("borrowed_from".into(), json!(accounts));
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::accounts::Account;

    #[test]
    fn the_test_app_starts_from_a_copy_and_the_original_stays_as_it_was() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (released, test) = (dir.path().join("Akyba"), dir.path().join("Akyba Test"));
        assert_eq!(offer(&released), None, "never used here: nothing to offer");
        std::fs::create_dir_all(released.join("accounts/claude-3f9a1c")).expect("folders");
        let original = r#"{
            "recent_projects": ["/code/acme-web", "/code/acme-api"], "text_size": 14, "made_later": true,
            "open_at_login": true, "phone": true, "trackers": ["clickup", "github"], "assistant_shown": "a1",
            "accounts": [{"id": "3f9a1c", "agent": "claude", "name": "Work", "share_settings": true}]
        }"#;
        std::fs::write(released.join("settings.json"), original).expect("settings");
        for kept_back in ["sessions.json", "windows.json", "routines.json", "phones.json", "clickup-token"] {
            std::fs::write(released.join(kept_back), "theirs").expect("a file");
        }

        assert_eq!(offer(&released), Some(Offer { repositories: 2, accounts: vec!["Work".into()] }));
        copy(&released, &test).expect("copied");

        let copied = read(&test).expect("settings");
        assert_eq!(copied["recent_projects"], json!(["/code/acme-web", "/code/acme-api"]));
        assert_eq!((&copied["text_size"], &copied["made_later"]), (&json!(14), &json!(true)));
        assert_eq!((&copied["open_at_login"], &copied["phone"]), (&json!(false), &json!(false)));
        assert_eq!(copied["trackers"], json!(["github"]), "a tracker whose token stays behind isn't connected");
        assert!(!copied.contains_key("assistant_shown"));
        // The account is found where the released app has it, and known not to be this app's.
        let account: Account = serde_json::from_value(copied["accounts"][0].clone()).expect("an account");
        assert!(account.is_borrowed());
        assert_eq!(
            crate::agents::accounts::folder(&test.join("accounts"), &account),
            released.join("accounts/claude-3f9a1c")
        );

        let there: Vec<_> =
            std::fs::read_dir(&test).expect("a folder").flatten().map(|file| file.file_name()).collect();
        assert_eq!(there, ["settings.json"], "nothing but the settings");
        assert_eq!(std::fs::read_to_string(released.join("settings.json")).expect("read"), original);
    }

    #[test]
    fn settings_that_cant_be_read_are_said_and_nothing_is_written() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (released, test) = (dir.path().join("Akyba"), dir.path().join("Akyba Test"));
        std::fs::create_dir_all(&released).expect("a folder");
        std::fs::write(released.join("settings.json"), "{\"text_size\": ").expect("half a file");
        assert_eq!(offer(&released), None);
        assert!(copy(&released, &test).is_err());
        assert!(!test.exists());
        // One folder for both would write over the original.
        std::fs::write(released.join("settings.json"), "{}").expect("settings");
        assert!(copy(&released, &released).is_err());
    }
}
