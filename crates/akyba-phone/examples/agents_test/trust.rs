//! Undoing the trust the test's made-up repo earns. Each agent asks once whether to trust a new
//! folder, the test answers yes, and the agent remembers it in its own config in the home folder:
//! Claude Code under `projects` in `~/.claude.json`, Codex as a `[projects."<path>"]` table in
//! `~/.codex/config.toml`, Antigravity in `trustedWorkspaces` in its `settings.json`. Left there,
//! every run adds a folder that no longer means anything, so the test takes out exactly its own
//! and nothing else. A file is only written when something in it was ours; the TOML is edited by
//! table, so the rest of it keeps its comments and layout.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Says whether a trusted folder is one of the test's.
type Ours<'a> = &'a dyn Fn(&str) -> bool;

/// One agent's config without the test's folders, or none when it had none of them.
type Edit = fn(&str, Ours) -> Option<String>;

/// Where each agent keeps the folders it trusts, under one home folder.
pub struct Configs {
    claude: PathBuf,
    codex: PathBuf,
    antigravity: PathBuf,
}

impl Configs {
    pub fn in_home(home: &Path) -> Self {
        Self {
            claude: home.join(".claude.json"),
            codex: home.join(".codex/config.toml"),
            antigravity: home.join(".gemini/antigravity-cli/settings.json"),
        }
    }

    /// The person's own, when the home folder is known.
    pub fn of_this_user() -> Option<Self> {
        std::env::var_os("HOME").map(|home| Self::in_home(Path::new(&home)))
    }

    /// Takes out every trusted folder `ours` says is the test's, and reports what failed.
    pub fn forget(&self, ours: &dyn Fn(&str) -> bool) {
        let edits: [(&Path, Edit); 3] = [
            (&self.claude, forget_in_claude),
            (&self.codex, forget_in_codex),
            (&self.antigravity, forget_in_antigravity),
        ];
        for (path, edit) in edits {
            // A missing file is an agent that isn't installed: nothing to undo.
            let Ok(text) = std::fs::read_to_string(path) else { continue };
            if let Some(kept) = edit(&text, ours)
                && let Err(error) = replace(path, &kept)
            {
                eprintln!("Couldn't take the test's folder out of {}: {error}", path.display());
            }
        }
    }
}

/// The folder and everything in it, as written or with its links resolved: an agent may have
/// written either (`/var` is `/private/var` on the Mac).
pub fn within(folder: &Path) -> impl Fn(&str) -> bool + use<> {
    let forms = spellings(folder);
    move |path| {
        forms
            .iter()
            .any(|form| path.strip_prefix(form.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
    }
}

/// Any run's folder (`akyba-agents-test-<seconds>` in `temp`): an earlier run stopped with
/// ctrl-c never got to take its own out, so the next one does.
pub fn any_run(temp: &Path) -> impl Fn(&str) -> bool + use<> {
    let forms = spellings(temp);
    move |path| {
        forms.iter().any(|form| {
            let Some(rest) = path.strip_prefix(form.as_str()).and_then(|rest| rest.strip_prefix("/akyba-agents-test-"))
            else {
                return false;
            };
            let stamp = rest.split('/').next().unwrap_or_default();
            !stamp.is_empty() && stamp.bytes().all(|byte| byte.is_ascii_digit())
        })
    }
}

fn spellings(folder: &Path) -> Vec<String> {
    let mut forms = vec![folder.to_path_buf()];
    if let Ok(resolved) = folder.canonicalize()
        && resolved != folder
    {
        forms.push(resolved);
    }
    forms.iter().map(|form| form.display().to_string().trim_end_matches('/').to_owned()).collect()
}

/// Claude Code's config without our folders, or none when it had none of them.
fn forget_in_claude(text: &str, ours: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut config: Value = serde_json::from_str(text).ok()?;
    let projects = config.get_mut("projects")?.as_object_mut()?;
    let before = projects.len();
    projects.retain(|path, _| !ours(path));
    (projects.len() != before).then(|| json_like(&config, text))
}

/// Antigravity's settings without our folders, or none when it had none of them.
fn forget_in_antigravity(text: &str, ours: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut settings: Value = serde_json::from_str(text).ok()?;
    let trusted = settings.get_mut("trustedWorkspaces")?.as_array_mut()?;
    let before = trusted.len();
    trusted.retain(|path| !path.as_str().is_some_and(ours));
    (trusted.len() != before).then(|| json_like(&settings, text))
}

/// Codex's config without our folders' tables, or none when it had none of them.
fn forget_in_codex(text: &str, ours: &dyn Fn(&str) -> bool) -> Option<String> {
    let mut config: toml_edit::DocumentMut = text.parse().ok()?;
    let projects = config.get_mut("projects")?.as_table_like_mut()?;
    let gone: Vec<String> = projects.iter().map(|(path, _)| path.to_owned()).filter(|path| ours(path)).collect();
    for path in &gone {
        projects.remove(path);
    }
    (!gone.is_empty()).then(|| config.to_string())
}

/// Both agents write their JSON indented by two spaces, as serde's pretty printer does; the
/// object keeps its order (`preserve_order`), and the file its last newline or none.
fn json_like(value: &Value, original: &str) -> String {
    let mut text = serde_json::to_string_pretty(value).expect("a JSON value always prints");
    if original.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Writes beside the file and moves it over, so an agent reading it meanwhile never sees half;
/// through a link to the file it points at, with the file's own permissions.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let path = path.canonicalize()?;
    let permissions = std::fs::metadata(&path)?.permissions();
    let mut beside = path.clone().into_os_string();
    beside.push(".akyba-agents-test");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, text)?;
    std::fs::set_permissions(&beside, permissions)?;
    std::fs::rename(&beside, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "/var/folders/ab/T/akyba-agents-test-1766150000";

    fn home_with(claude: &str, codex: &str, antigravity: &str) -> tempfile::TempDir {
        let home = tempfile::tempdir().expect("a home");
        let configs = Configs::in_home(home.path());
        for (path, text) in [(&configs.claude, claude), (&configs.codex, codex), (&configs.antigravity, antigravity)] {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
            std::fs::write(path, text).expect("the fixture");
        }
        home
    }

    fn read(home: &tempfile::TempDir) -> [String; 3] {
        let configs = Configs::in_home(home.path());
        [&configs.claude, &configs.codex, &configs.antigravity]
            .map(|path| std::fs::read_to_string(path).expect("the file"))
    }

    const CLAUDE: &str = r#"{
  "numStartups": 12,
  "projects": {
    "/code/acme-web": {
      "allowedTools": [],
      "hasTrustDialogAccepted": true
    },
    "/var/folders/ab/T/akyba-agents-test-1766150000/acme-web": {
      "allowedTools": [],
      "hasTrustDialogAccepted": true
    },
    "/var/folders/ab/T/akyba-agents-test-17661500001": {
      "hasTrustDialogAccepted": true
    }
  },
  "userID": "abc"
}
"#;

    const CODEX: &str = r#"# My Codex settings
model = "gpt-6"

[tui]
notification_method = "osc9" # the terminal's own

[projects."/code/acme-web"]
trust_level = "trusted"

[projects."/var/folders/ab/T/akyba-agents-test-1766150000/acme-web"]
trust_level = "trusted"

[projects."/code/other"]
trust_level = "untrusted"
"#;

    const ANTIGRAVITY: &str = r#"{
  "theme": "dark",
  "trustedWorkspaces": [
    "/code/acme-web",
    "/var/folders/ab/T/akyba-agents-test-1766150000/acme-web"
  ]
}"#;

    #[test]
    fn only_the_runs_own_folders_go() {
        let home = home_with(CLAUDE, CODEX, ANTIGRAVITY);
        Configs::in_home(home.path()).forget(&within(Path::new(RUN)));
        let [claude, codex, antigravity] = read(&home);
        assert_eq!(
            claude,
            CLAUDE.replace(
                "    \"/var/folders/ab/T/akyba-agents-test-1766150000/acme-web\": {\n      \"allowedTools\": [],\n      \"hasTrustDialogAccepted\": true\n    },\n",
                ""
            ),
            "a folder whose name only starts the same stays"
        );
        assert_eq!(
            codex,
            CODEX.replace(
                "[projects.\"/var/folders/ab/T/akyba-agents-test-1766150000/acme-web\"]\ntrust_level = \"trusted\"\n\n",
                ""
            ),
            "comments, order and spacing stay"
        );
        assert_eq!(
            antigravity,
            "{\n  \"theme\": \"dark\",\n  \"trustedWorkspaces\": [\n    \"/code/acme-web\"\n  ]\n}"
        );
    }

    #[test]
    fn files_without_the_folder_are_not_written() {
        let untouched =
            ["{ \"projects\": {\"/code/acme-web\": {}} }", "model = \"gpt-6\"\n", "{\"trustedWorkspaces\":[]}"];
        let home = home_with(untouched[0], untouched[1], untouched[2]);
        Configs::in_home(home.path()).forget(&within(Path::new(RUN)));
        assert_eq!(read(&home), untouched.map(str::to_owned), "not even reformatted");
    }

    #[test]
    fn a_missing_or_broken_config_is_left_alone() {
        let home = tempfile::tempdir().expect("a home");
        Configs::in_home(home.path()).forget(&within(Path::new(RUN)));
        assert_eq!(std::fs::read_dir(home.path()).expect("the home").count(), 0, "nothing made");
        let broken = home_with("{ not json", "[projects.\"", "");
        Configs::in_home(broken.path()).forget(&within(Path::new(RUN)));
        assert_eq!(read(&broken), ["{ not json", "[projects.\"", ""].map(str::to_owned));
    }

    #[test]
    fn a_resolved_spelling_is_ours_too() {
        let temp = tempfile::tempdir().expect("a temp folder");
        let real = temp.path().canonicalize().expect("resolved");
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        let ours = within(&link);
        assert!(ours(&link.display().to_string()));
        assert!(ours(&format!("{}/acme-web", real.display())));
        assert!(!ours(&format!("{}-other", real.display())));
    }

    #[test]
    fn earlier_runs_are_recognised_by_their_folder_name() {
        let any = any_run(Path::new("/var/folders/ab/T/"));
        assert!(any(RUN));
        assert!(any(&format!("{RUN}/acme-web")));
        assert!(!any("/var/folders/ab/T/akyba-agents-test-"));
        assert!(!any("/var/folders/ab/T/akyba-agents-test-12x"));
        assert!(!any("/var/folders/ab/T/other/akyba-agents-test-1"));
        assert!(!any("/code/acme-web"));
    }
}
