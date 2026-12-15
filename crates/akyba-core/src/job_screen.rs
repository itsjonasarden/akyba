//! What a command that runs unseen is at, read from its terminal: an agent's login or install, or
//! `gh`'s. Its row says it in words, so nobody has to read the terminal; and when the command waits
//! for something only typing gives it, that's noticed, so nobody waits behind a question they can't
//! see.
//!
//! What each can ask, as of December 2026: `claude auth login` takes a code pasted back, which its
//! page shows only when it can't reach this Mac, and offers that from the start; `agy login` the same,
//! and may ask how to log in first; `codex login` and `gh auth login` (told not to prompt) nothing;
//! the installers nothing as they're run here, but Homebrew or a shell's startup files may ask for a
//! password. What isn't known for certain shows after a while (`opens`).

use std::time::Duration;

use crate::setup_job::Doing;

/// Something only typing gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Password,
    Code,
    Choice,
    Answer,
}

/// What its screen says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub need: Option<Need>,
    /// The page it printed, for a browser that didn't open.
    pub page: Option<String>,
    /// It takes a code pasted back, if the page shows one.
    pub takes_code: bool,
}

/// How long nothing new has to show before the last line, ending as a question does, is one.
const QUIET_QUESTION: Duration = Duration::from_secs(5);

/// Reads `screen`, its lines whole however narrow the terminal; `hidden` when what's typed there
/// doesn't show, as for a password, and `quiet`, how long nothing new has.
#[must_use]
pub fn read(screen: &[String], hidden: bool, quiet: Duration) -> Reading {
    let lines: Vec<&str> = screen.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).collect();
    let page = lines.iter().rev().find_map(|line| link(line)).map(str::to_owned);
    let lower: Vec<String> = lines.iter().map(|line| line.to_lowercase()).collect();
    let about_code = |line: &String| line.contains("paste") && line.contains("code");
    let optional = |line: &String| about_code(line) && (line.contains("if prompted") || line.starts_with("or,"));
    let takes_code = lower.iter().any(optional);
    let need = lower.last().and_then(|last| {
        let asks_yes = ["[y/n]", "(y/n)", "(yes/no"].iter().any(|ask| last.contains(ask));
        let menu = lower
            .iter()
            .any(|line| line.contains("select login method") || line.contains("how do you want to sign in"));
        if hidden || ((last.contains("password") || last.contains("passphrase")) && last.ends_with(':')) {
            Some(Need::Password)
        } else if optional(last) {
            None
        } else if about_code(last) || last.starts_with("enter the authorization code") {
            Some(Need::Code)
        } else if menu {
            Some(Need::Choice)
        } else if asks_yes || (quiet >= QUIET_QUESTION && last.ends_with(['?', ':', '>'])) {
            Some(Need::Answer)
        } else {
            None
        }
    });
    Reading { need, page, takes_code }
}

/// The first web address in `line`.
fn link(line: &str) -> Option<&str> {
    let rest = &line[line.find("https://")?..];
    let end = rest.find(|letter: char| letter.is_whitespace() || "\"'<>`".contains(letter)).unwrap_or(rest.len());
    let address = rest[..end].trim_end_matches(['.', ',', ')']);
    (address.len() > "https://".len()).then_some(address)
}

/// How long a login waits on the browser before its terminal opens, in case it wants a code back.
const LONG_LOGIN: Duration = Duration::from_secs(60);
/// How long an install may print nothing.
const LONG_INSTALL: Duration = Duration::from_secs(90);

/// Why the terminal opens by itself, in the words the row says it with; none while there's nothing
/// to do there. `reading` says it for certain; past a fixed wait, it opens just in case.
#[must_use]
pub fn opens(doing: Doing, reading: &Reading, quiet: Duration) -> Option<&'static str> {
    match reading.need {
        Some(Need::Password) => return Some("It needs your password, below."),
        Some(Need::Code) => return Some("Paste the code from the page below."),
        Some(Need::Choice) => return Some("Choose how to log in, below."),
        Some(Need::Answer) => return Some("It asks something, below."),
        None => {}
    }
    match doing {
        Doing::LogIn if quiet >= LONG_LOGIN && reading.takes_code => {
            Some("If your browser shows a code, paste it below.")
        }
        Doing::Install if quiet >= LONG_INSTALL => Some("It's taking long. See below what it's at."),
        _ => None,
    }
}

/// Why it didn't work, in plain words, when what it printed makes that clear.
#[must_use]
pub fn why(screen: &[String]) -> Option<&'static str> {
    const WHYS: [(&[&str], &str); 9] = [
        (&["context deadline exceeded", "code has expired", "expired_token", "token expired"], "The code ran out."),
        (&["access_denied", "authorization was denied", "user denied"], "It was turned down in the browser."),
        (
            &[
                "could not resolve host",
                "no such host",
                "failed to lookup address",
                "network is unreachable",
                "error connecting",
                "connection refused",
                "check your internet connection",
            ],
            "This Mac couldn't reach the internet.",
        ),
        (&["checksum verification failed", "checksum does not match"], "The download was damaged."),
        (&["not signed by github"], "The download isn't signed by GitHub."),
        (&["there is a gh in"], "There's a gh in ~/.local/bin already."),
        (&["no space left on device"], "The disk is full."),
        (&["permission denied", "operation not permitted"], "It isn't allowed to write where it installs."),
        (&["login interrupted", "login cancelled", "login canceled"], "The login was cancelled."),
    ];
    // The newest line says most: an installer may have got over an earlier one.
    screen.iter().rev().map(|line| line.to_lowercase()).find_map(|line| {
        WHYS.iter().find(|(signs, _)| signs.iter().any(|sign| line.contains(sign))).map(|(_, words)| *words)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Duration = Duration::ZERO;

    fn lines(screen: &str) -> Vec<String> {
        screen.lines().map(str::to_owned).collect()
    }

    const CLAUDE: &str = "$ claude auth login\nOpening browser to sign in…\nIf the browser didn't open, visit: https://claude.ai/oauth/authorize?code=true&client_id=1\n\nPaste code here if prompted >";

    #[test]
    fn a_login_in_the_browser_needs_nothing_typed() {
        let claude = read(&lines(CLAUDE), false, NOW);
        assert_eq!(claude.need, None, "it offers that from the start");
        assert!(claude.takes_code);
        assert_eq!(claude.page.as_deref(), Some("https://claude.ai/oauth/authorize?code=true&client_id=1"));
        let codex = "Starting local login server on http://localhost:1455.\nIf your browser did not open, navigate to this URL to authenticate:\n\nhttps://auth.openai.com/oauth/authorize?x=1\n\nOn a remote or headless machine? Use `codex login --device-auth` instead.";
        let codex = read(&lines(codex), false, Duration::from_secs(600));
        assert_eq!((codex.need, codex.takes_code), (None, false));
        assert_eq!(codex.page.as_deref(), Some("https://auth.openai.com/oauth/authorize?x=1"));
        assert_eq!(opens(Doing::LogIn, &codex, Duration::from_secs(600)), None, "nothing to type there, ever");
        let agy = "Opening your browser to sign in with Google...\nIf the browser doesn't open automatically, visit:\n  https://accounts.google.com/o/oauth2/auth?x=1\nOr, paste the authorization code here and press Enter:";
        let agy = read(&lines(agy), false, Duration::from_secs(20));
        assert_eq!((agy.need, agy.takes_code), (None, true));
    }

    #[test]
    fn a_long_wait_for_the_browser_opens_where_a_code_goes() {
        let claude = read(&lines(CLAUDE), false, NOW);
        assert_eq!(opens(Doing::LogIn, &claude, Duration::from_secs(59)), None);
        assert!(opens(Doing::LogIn, &claude, Duration::from_secs(60)).is_some_and(|words| words.contains("code")));
    }

    #[test]
    fn what_only_typing_gives_is_noticed() {
        let need = |screen: &str, hidden, quiet| read(&lines(screen), hidden, quiet).need;
        assert_eq!(need("==> Installing\nPassword:", false, NOW), Some(Need::Password));
        assert_eq!(need("==> Installing\n", true, NOW), Some(Need::Password), "typing doesn't show");
        assert_eq!(need("Then paste the authorization code from the page:", false, NOW), Some(Need::Code));
        assert_eq!(need("Enter the authorization code:", false, NOW), Some(Need::Code));
        assert_eq!(need("Select login method:\n> Google\n  Other sign-in options", false, NOW), Some(Need::Choice));
        assert_eq!(need("Start Codex now? [y/N]", false, NOW), Some(Need::Answer));
        assert_eq!(need("Which shell do you use?", false, NOW), None, "it may go on by itself");
        assert_eq!(need("Which shell do you use?", false, Duration::from_secs(5)), Some(Need::Answer));
        assert_eq!(need("==> Downloading gh", false, Duration::from_secs(30)), None);
        assert_eq!(need("", false, NOW), None);
    }

    #[test]
    fn an_install_that_says_nothing_for_long_opens() {
        let quiet = read(&lines("==> Pouring gh"), false, Duration::from_secs(90));
        assert_eq!(opens(Doing::Install, &quiet, Duration::from_secs(89)), None);
        assert!(opens(Doing::Install, &quiet, Duration::from_secs(90)).is_some());
        assert_eq!(opens(Doing::LogIn, &quiet, Duration::from_secs(90)), None);
    }

    #[test]
    fn says_why_when_its_clear() {
        let why = |screen: &str| super::why(&lines(screen));
        assert_eq!(why("failed to authenticate via web browser: context deadline exceeded"), Some("The code ran out."));
        assert_eq!(why("curl: (6) Could not resolve host: claude.ai"), Some("This Mac couldn't reach the internet."));
        assert_eq!(why("Checksum verification failed"), Some("The download was damaged."));
        assert_eq!(why("Login cancelled."), Some("The login was cancelled."));
        assert_eq!(why("permission denied\nno space left on device"), Some("The disk is full."), "the newest");
        assert_eq!(why("Something went wrong (17)"), None);
    }
}
