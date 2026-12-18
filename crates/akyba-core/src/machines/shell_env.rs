//! The environment a pane's shell starts with.

/// Variables a running Claude Code session sets for its children. Akyba may itself be started from
/// a terminal where Claude runs; passed on, they make every Claude in a Akyba pane think it is a
/// child session, which turns its transcript off: no `/resume`, no saved name (Phase 0).
fn is_claude_session_marker(key: &str) -> bool {
    matches!(
        key,
        "CLAUDECODE"
            | "CLAUDE_PID"
            | "CLAUDE_EFFORT"
            | "CLAUDE_CODE_ENTRYPOINT"
            | "CLAUDE_CODE_EXECPATH"
            | "CLAUDE_CODE_CHILD_SESSION"
    ) || key.starts_with("CLAUDE_CODE_SESSION_")
        || key.starts_with("CLAUDE_CODE_MESSAGING_")
}

/// Marks where the login shell's `PATH` starts in its output, past anything its startup files print.
const PATH_MARKER: &str = "__AKYBA_PATH__";

/// Where the agents' own installers put them, in the person's home. Codex's adds it to their shell's
/// files; Claude Code's only says to, so on a new Mac no shell would find it.
const INSTALLS: &str = ".local/bin";

/// `path` with the folder agents install into at its end, when it isn't in it: whatever the person
/// put on their `PATH` still comes first.
#[must_use]
pub fn with_installs(path: &str, home: Option<&str>) -> String {
    let Some(home) = home.filter(|home| !home.is_empty()) else { return path.to_owned() };
    let folder = format!("{}/{INSTALLS}", home.trim_end_matches('/'));
    if path.split(':').any(|entry| entry.trim_end_matches('/') == folder) {
        path.to_owned()
    } else if path.is_empty() {
        folder
    } else {
        format!("{path}:{folder}")
    }
}

/// The `PATH` the user's login shell sets up. An app started from Finder gets only the system's
/// short `PATH`, without Homebrew, nvm or `~/.cargo/bin`; tools Akyba runs (formatters) need the
/// real one. The shell starts with the `PATH` a pane's does, so what's found on the answer is found
/// in a pane too. `None` when the shell cannot be asked.
pub fn login_path() -> Option<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
    let (path, home) = (std::env::var("PATH").unwrap_or_default(), std::env::var("HOME").ok());
    let output = std::process::Command::new(shell)
        .env("PATH", with_installs(&path, home.as_deref()))
        .args(["-ilc", &format!("printf '\\n{PATH_MARKER}%s\\n' \"$PATH\"")])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    parse_login_path(&String::from_utf8_lossy(&output.stdout))
}

fn parse_login_path(output: &str) -> Option<String> {
    output.lines().find_map(|line| line.strip_prefix(PATH_MARKER)).map(str::to_owned).filter(|path| !path.is_empty())
}

/// The app's own environment minus Claude's session markers, its `PATH` reaching the agents'
/// installs, with `extra` added last.
pub fn shell_env<I, K, V>(base: I, extra: &[(&str, &str)]) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<String>,
    V: Into<String>,
{
    let mut env: Vec<(String, String)> = base
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .filter(|(key, _)| !is_claude_session_marker(key) && !extra.iter().any(|(e, _)| e == key))
        .collect();
    let home = env.iter().find(|(key, _)| key == "HOME").map(|(_, home)| home.clone());
    if let Some((_, path)) = env.iter_mut().find(|(key, _)| key == "PATH") {
        *path = with_installs(path, home.as_deref());
    }
    env.extend(extra.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(env: &[(String, String)]) -> Vec<&str> {
        env.iter().map(|(key, _)| key.as_str()).collect()
    }

    #[test]
    fn drops_the_markers_a_parent_claude_session_sets() {
        let base = [
            ("PATH", "/usr/bin"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_PID", "42"),
            ("CLAUDE_EFFORT", "high"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
            ("CLAUDE_CODE_EXECPATH", "/x"),
            ("CLAUDE_CODE_SESSION_ID", "abc"),
            ("CLAUDE_CODE_SESSION_ATTENDED", "1"),
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("CLAUDE_CODE_MESSAGING_SOCKET", "/tmp/s"),
            ("CLAUDE_CODE_MESSAGING_TOKEN", "t"),
        ];
        assert_eq!(keys(&shell_env(base, &[])), ["PATH"]);
    }

    #[test]
    fn keeps_claude_settings_a_user_sets_on_purpose() {
        let base = [("CLAUDE_CONFIG_DIR", "/c"), ("CLAUDE_CODE_DISABLE_MOUSE", "1")];
        assert_eq!(keys(&shell_env(base, &[])), ["CLAUDE_CONFIG_DIR", "CLAUDE_CODE_DISABLE_MOUSE"]);
    }

    #[test]
    fn a_shell_reaches_where_agents_install() {
        let path = |base: &[(&str, &str)]| {
            let env = shell_env(base.iter().copied(), &[]);
            env.into_iter().find(|(key, _)| key == "PATH").map(|(_, path)| path)
        };
        let home = ("HOME", "/Users/sam");
        assert_eq!(path(&[("PATH", "/usr/bin:/bin"), home]).as_deref(), Some("/usr/bin:/bin:/Users/sam/.local/bin"));
        let theirs = "/Users/sam/.local/bin/:/usr/bin";
        assert_eq!(path(&[("PATH", theirs), home]).as_deref(), Some(theirs), "already there, where they put it");
        assert_eq!(path(&[("PATH", "/usr/bin")]).as_deref(), Some("/usr/bin"), "no home to look in");
        assert_eq!(with_installs("", Some("/Users/sam")), "/Users/sam/.local/bin");
    }

    #[test]
    fn extras_replace_inherited_values() {
        let env = shell_env([("TERM", "dumb")], &[("TERM", "xterm-256color")]);
        assert_eq!(env, [("TERM".to_owned(), "xterm-256color".to_owned())]);
    }

    #[test]
    fn the_login_path_is_read_past_whatever_the_shell_prints() {
        let output = "Welcome back!\n\n__AKYBA_PATH__/opt/homebrew/bin:/usr/bin\n";
        assert_eq!(parse_login_path(output).as_deref(), Some("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(parse_login_path("no marker here"), None);
    }
}
