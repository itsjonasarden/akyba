//! What a command that runs unseen is at, read from its terminal: an agent's login or install, or
//! `gh`'s. Its row says it in words, so nobody has to read the terminal; and when the command waits
//! for something only typing gives it, that's noticed, so nobody waits behind a question they can't
//! see.
//!
//! What each can ask, as of December 2026: `claude auth login` takes a code pasted back, which its
//! page shows only when it can't reach this Mac, and offers that from the start; `agy login` the same,
//! and may ask how to log in first; `codex login` and `gh auth login` (told not to prompt) nothing;
//! the installers nothing as they're run here, but Homebrew or a shell's startup files may ask for a
//! password. A login that takes a code shows its terminal after a while (`opens`).

use std::time::Duration;

use crate::git::setup_job::Doing;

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
/// How long an install may print nothing before it's said to be slow.
const LONG_INSTALL: Duration = Duration::from_secs(90);

/// Why the terminal opens by itself, in the words the row says it with; none while there's nothing
/// to type there. `reading` says it for certain; a login that takes a code opens after a fixed wait.
#[must_use]
pub fn opens(doing: Doing, reading: &Reading, quiet: Duration) -> Option<&'static str> {
    match reading.need {
        Some(Need::Password) => return Some("It needs your password, below."),
        Some(Need::Code) => return Some("Paste the code from the page below."),
        Some(Need::Choice) => return Some("Choose how to log in, below."),
        Some(Need::Answer) => return Some("It asks something, below."),
        None => {}
    }
    (doing == Doing::LogIn && quiet >= LONG_LOGIN && reading.takes_code)
        .then_some("If your browser shows a code, paste it below.")
}

/// Whether an install has been silent so long that its log is offered while it runs.
#[must_use]
pub fn slow(doing: Doing, quiet: Duration) -> bool {
    doing == Doing::Install && quiet >= LONG_INSTALL
}

/// What the command printed, for someone to read: without the command itself, which its terminal
/// shows first, what a shell's startup files said before that, and empty lines around it.
#[must_use]
pub fn log(printed: &[String]) -> Vec<String> {
    let start = printed.iter().position(|line| line.starts_with("$ ")).map_or(0, |command| command + 1);
    let said = &printed[start..];
    let first = said.iter().position(|line| !line.is_empty()).unwrap_or(said.len());
    let last = said.iter().rposition(|line| !line.is_empty()).map_or(first, |last| last + 1);
    said[first..last].to_vec()
}

/// `result` ("Didn't install.") and why, in one sentence each: in plain words when that's known,
/// else in the command's own last line that says something.
#[must_use]
pub fn outcome(result: &str, log: &[String]) -> String {
    let reason = why(log).map(str::to_owned).or_else(|| log.iter().rev().find_map(|line| meaning(line)));
    reason.map_or_else(|| result.to_owned(), |reason| format!("{result} {reason}"))
}

/// `line` as a sentence, if it can say why something failed: not what was being done, a question, an
/// address or a drawing.
fn meaning(line: &str) -> Option<String> {
    const LONGEST: usize = 120;
    let mut words = line.trim().trim_start_matches(|letter: char| !letter.is_alphanumeric());
    // Who says it ("error:", "curl: (22)") isn't why.
    if let Some((who, rest)) = words.split_once(": ")
        && (!who.contains(' ') || who.to_lowercase().starts_with("error "))
    {
        words = rest.trim_start();
        if let Some((number, rest)) = words.strip_prefix('(').and_then(|rest| rest.split_once(") "))
            && number.chars().all(|digit| digit.is_ascii_digit())
        {
            words = rest;
        }
    }
    let doing = words.split(' ').next().is_some_and(|word| word.ends_with("ing"));
    let unfinished = words.ends_with([':', '>', '?', '…']) || words.ends_with("...");
    let says = words.contains(' ') && words.chars().any(char::is_alphabetic) && words.chars().count() <= LONGEST;
    if !says || doing || unfinished || words.contains("://") {
        return None;
    }
    let mut letters = words.chars();
    let mut sentence: String = letters.next()?.to_uppercase().chain(letters).collect();
    if !sentence.ends_with(['.', '!']) {
        sentence.push('.');
    }
    Some(sentence)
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
    fn an_install_that_says_nothing_for_long_is_slow_and_stays_closed() {
        let quiet = read(&lines("==> Pouring gh"), false, Duration::from_secs(90));
        assert_eq!(opens(Doing::Install, &quiet, Duration::from_mins(15)), None, "there's nothing to type");
        assert!(!slow(Doing::Install, Duration::from_secs(89)));
        assert!(slow(Doing::Install, Duration::from_secs(90)));
        assert!(!slow(Doing::LogIn, Duration::from_mins(15)), "that waits for someone");
    }

    #[test]
    fn the_log_is_what_the_command_said() {
        let printed = lines("Last login: today\n$ curl x | bash\n\nDownloading\n\nThe download is damaged.\n\n\n");
        assert_eq!(log(&printed), ["Downloading", "", "The download is damaged."]);
        assert_eq!(log(&lines("$ codex login\n\n")), Vec::<String>::new());
        assert_eq!(log(&lines("no command here")), ["no command here"]);
    }

    #[test]
    fn a_failure_says_the_result_and_why() {
        let said = |screen: &str| outcome("Didn't install.", &lines(screen));
        assert_eq!(
            said("Downloading Antigravity 1.4.2\nChecking the download\nThe download is damaged."),
            "Didn't install. The download is damaged."
        );
        assert_eq!(
            said("curl: (6) Could not resolve host: x"),
            "Didn't install. This Mac couldn't reach the internet."
        );
        assert_eq!(
            said("curl: (22) The requested URL returned error: 404"),
            "Didn't install. The requested URL returned error: 404."
        );
        assert_eq!(
            said("Error logging in: the login was not completed"),
            "Didn't install. The login was not completed."
        );
        assert_eq!(said("✗ error: macOS 12 is too old\n"), "Didn't install. MacOS 12 is too old.");
        assert_eq!(said("Unsupported chip\nSee https://example.com/help\n####"), "Didn't install. Unsupported chip.");
        for nothing in
            ["", "Downloading Antigravity 1.4.2", "Opening browser to sign in...", "Paste code here >", "####"]
        {
            assert_eq!(said(nothing), "Didn't install.", "{nothing}");
        }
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
