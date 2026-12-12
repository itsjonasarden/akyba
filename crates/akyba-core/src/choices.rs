//! The numbered answers an agent offers on its screen ("1. Yes", "2. Yes, and don't ask again for
//! pnpm db:*", "3. No"), read so a phone can show them in the agent's own words and order. Claude
//! Code and Codex both draw their permission and question prompts this way; a key hint after an
//! answer ("(y)", "(esc)") is the key that picks it, else its number does.

/// One answer, and the key that picks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What to type: a number, a letter from the hint, or `esc`.
    pub key: String,
    pub label: String,
}

impl Choice {
    /// The bytes that pick it in the terminal.
    pub fn bytes(&self) -> Vec<u8> {
        if self.key.eq_ignore_ascii_case("esc") { vec![0x1b] } else { self.key.as_bytes().to_vec() }
    }
}

/// The last run of numbered answers on the screen, from 1 up, at least two; none when the screen
/// shows no such list. Lines between answers (an answer's description) are skipped.
pub fn choices(screen: &[String]) -> Vec<Choice> {
    let mut found: Vec<Choice> = Vec::new();
    let mut best: Vec<Choice> = Vec::new();
    for line in screen {
        let Some((number, rest)) = numbered(line) else { continue };
        if number == 1 {
            if found.len() >= 2 {
                best = std::mem::take(&mut found);
            }
            found.clear();
        } else if number != found.len() + 1 {
            continue;
        }
        let (label, hint) = split_hint(rest);
        if label.is_empty() {
            continue;
        }
        found.push(Choice { key: hint.unwrap_or_else(|| number.to_string()), label });
    }
    if found.len() >= 2 { found } else { best }
}

/// The answer a phone picked, if the screen still offers it: from the answers on screen while the
/// agent waits for the user, or from Claude's selector when no hook said it waits (a hook asking
/// to confirm a command, a question, a plan to approve), which is how the phone was shown them.
pub fn offered(screen: &[String], waiting: bool, key: &str) -> Option<Choice> {
    let mut on_screen = if waiting { choices(screen) } else { Vec::new() };
    if on_screen.is_empty() {
        on_screen = selector(screen).map(|(_, found)| found).unwrap_or_default();
    }
    on_screen.into_iter().find(|choice| choice.key == key)
}

/// Claude Code's selector at the bottom of the screen, when it asks something: the question above
/// it (empty when the line there isn't one) and its answers. It counts only with the `❯` cursor on
/// one of the answers, so a numbered list in an agent's reply never does. For a prompt whose hook
/// never came (a question, a plan to approve, an older plugin), this is what the phone answers.
pub fn selector(screen: &[String]) -> Option<(String, Vec<Choice>)> {
    let bottom = bottom(screen, SELECTOR_LINES);
    // The last run of numbered lines, from 1 up, by where they are.
    let (mut run, mut last): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for (at, line) in bottom.iter().enumerate() {
        let Some((number, _)) = numbered(line) else { continue };
        if number == 1 {
            if run.len() >= 2 {
                last = std::mem::take(&mut run);
            }
            run = vec![at];
        } else if number == run.len() + 1 {
            run.push(at);
        }
    }
    let run = if run.len() >= 2 { run } else { last };
    let (&first, _) = run.split_first()?;
    if !run.iter().any(|&at| on_cursor(&bottom[at])) {
        return None;
    }
    let found = choices(&bottom[first..]);
    if found.len() < 2 {
        return None;
    }
    let above = bottom[..first].iter().rev().map(|line| unboxed(line)).find(|line| !line.is_empty());
    let question = above.filter(|line| line.ends_with('?')).unwrap_or_default().to_owned();
    Some((question, found))
}

/// The last `lines` lines that have something on them: an agent drawing inline leaves the rows
/// under it blank.
pub fn bottom(screen: &[String], lines: usize) -> &[String] {
    let used = screen.iter().rposition(|line| !line.trim().is_empty()).map_or(0, |last| last + 1);
    &screen[used.saturating_sub(lines)..used]
}

/// How far up from the bottom a selector is looked for.
const SELECTOR_LINES: usize = 15;

/// A line without the box drawn around it, trimmed.
fn unboxed(line: &str) -> &str {
    line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '│' | '|' | '┃' | '╭' | '╮' | '╰' | '╯' | '─'))
}

/// Whether the selector's cursor is on this line: `❯ 2. No`.
fn on_cursor(line: &str) -> bool {
    unboxed(line).starts_with('❯')
}

/// A line's number and the words after it, if it's an answer: "❯ 1. Yes" or "│   2. No │".
fn numbered(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_matches(|c: char| c.is_whitespace() || matches!(c, '│' | '|' | '┃'));
    let line = line
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '❯' | '›' | '>' | '▶' | '→' | '●' | '○' | '◯'));
    let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 1 {
        return None;
    }
    let rest = line[digits.len()..].strip_prefix(['.', ')'])?;
    if !rest.starts_with(' ') {
        return None;
    }
    Some((digits.parse().ok()?, rest.trim()))
}

/// The words, and the key in a trailing hint like "(y)" or "(esc)".
fn split_hint(words: &str) -> (String, Option<String>) {
    if let Some(open) = words.rfind('(')
        && words.ends_with(')')
    {
        let hint = &words[open + 1..words.len() - 1];
        let is_key = hint.eq_ignore_ascii_case("esc")
            || (hint.chars().count() == 1 && hint.chars().all(|c| c.is_ascii_alphanumeric()));
        if is_key {
            return (words[..open].trim().to_owned(), Some(hint.to_ascii_lowercase()));
        }
    }
    (words.to_owned(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn reads_claude_codes_permission_prompt() {
        let found = choices(&screen(
            "⏺ Bash(pnpm db:migrate)\n╭──────────╮\n│ Bash command │\n│   pnpm db:migrate │\n│ Do you want to proceed? │\n│ ❯ 1. Yes │\n│   2. Yes, and don't ask again for pnpm db:* commands in /code/acme-web │\n│   3. No, and tell Claude what to do differently (esc) │\n╰──────────╯",
        ));
        assert_eq!(
            found,
            vec![
                Choice { key: "1".into(), label: "Yes".into() },
                Choice {
                    key: "2".into(),
                    label: "Yes, and don't ask again for pnpm db:* commands in /code/acme-web".into()
                },
                Choice { key: "esc".into(), label: "No, and tell Claude what to do differently".into() },
            ]
        );
        assert_eq!(found[2].bytes(), vec![0x1b]);
    }

    #[test]
    fn reads_a_question_with_descriptions_between_answers() {
        let found = choices(&screen(
            "☐ Storage\n\nWhere should sessions live?\n\n❯ 1. Postgres table\n     Keeps them with the users.\n  2. Redis\n     Faster, gone on restart.\n  3. Type something.",
        ));
        let labels: Vec<&str> = found.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["Postgres table", "Redis", "Type something."]);
    }

    #[test]
    fn reads_codexs_keys_from_their_hints() {
        let found = choices(&screen(
            "Allow command?\n› 1. Yes, proceed (y)\n  2. Yes, and don't ask again for this command (a)\n  3. No, and tell Codex what to do differently (esc)",
        ));
        let keys: Vec<&str> = found.iter().map(|choice| choice.key.as_str()).collect();
        assert_eq!(keys, ["y", "a", "esc"]);
        assert_eq!(found[0].label, "Yes, proceed");
    }

    #[test]
    fn finds_claudes_selector_for_a_bash_permission() {
        let (question, found) = selector(&screen(
            "⏺ Bash(pnpm test)\n╭──────────────────────────╮\n│ Bash command │\n│   pnpm test │\n│ Do you want to proceed? │\n│ ❯ 1. Yes │\n│   2. Yes, and don't ask again for pnpm test commands in /code/acme-web │\n│   3. No, and tell Claude what to do differently (esc) │\n╰──────────────────────────╯",
        ))
        .expect("a selector");
        assert_eq!(question, "Do you want to proceed?");
        assert_eq!(found.len(), 3);
        assert_eq!(found[2].key, "esc");
    }

    #[test]
    fn finds_a_question_with_three_options_and_the_cursor_further_down() {
        let (question, found) = selector(&screen(
            "⏺ I need to know where sessions should live.\n\n☐ Storage\n\nWhere should sessions live?\n\n  1. Postgres table\n     Keeps them with the users.\n❯ 2. Redis\n     Faster, gone on restart.\n  3. Cookie\n     Nothing on the server.\n  4. Type something.\n\nEnter to select · ↑/↓ to navigate · Esc to cancel",
        ))
        .expect("a selector");
        assert_eq!(question, "Where should sessions live?");
        let labels: Vec<&str> = found.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["Postgres table", "Redis", "Cookie", "Type something."]);
    }

    #[test]
    fn finds_plan_approval() {
        let (question, found) = selector(&screen(
            "╭────────────────────────────╮\n│ Ready to code? │\n│ │\n│ Here is Claude's plan: │\n│ 1. Round VAT to cents in the cart │\n│ 2. Add a test for 0.005 │\n│ │\n│ Would you like to proceed? │\n│ │\n│ ❯ 1. Yes, and auto-accept edits │\n│   2. Yes, and manually approve edits │\n│   3. No, keep planning │\n╰────────────────────────────╯",
        ))
        .expect("a selector");
        assert_eq!(question, "Would you like to proceed?");
        assert_eq!(found[0].label, "Yes, and auto-accept edits");
        assert_eq!(found.len(), 3, "the plan's own numbered steps aren't answers");
    }

    #[test]
    fn the_blank_rows_under_an_inline_screen_dont_hide_the_selector() {
        let mut lines = screen("Where should sessions live?\n❯ 1. Postgres table\n  2. Redis");
        lines.extend(std::iter::repeat_n(String::new(), 40));
        assert_eq!(
            selector(&lines).map(|(question, found)| (question, found.len())),
            Some(("Where should sessions live?".to_owned(), 2))
        );
    }

    #[test]
    fn a_numbered_list_in_a_reply_is_no_selector() {
        assert_eq!(
            selector(&screen(
                "⏺ Here's what I changed:\n\n  1. Rounded VAT to cents\n  2. Added a test for 0.005\n  3. Updated the changelog\n\n> \n  ? for shortcuts"
            )),
            None
        );
        assert_eq!(selector(&screen("Pick one?\n❯ 1. Only one")), None);
    }

    #[test]
    fn takes_the_last_list_and_ignores_what_isnt_one() {
        assert_eq!(choices(&screen("1. only one\nsome text")), []);
        assert_eq!(choices(&screen("Step 1 of 3\n2025. a year")), []);
        let found = choices(&screen("1. old\n2. list\n\n1. Yes\n2. No"));
        assert_eq!(found.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Yes", "No"]);
    }

    #[test]
    fn a_selector_is_answered_without_a_hook_having_said_so() {
        let screen: Vec<String> = [
            " Hook PreToolUse:Bash requires confirmation for this command:",
            " Do you want to proceed?",
            " ❯ 1. Yes",
            "   2. No",
            "",
            " tab to amend · esc to cancel",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(offered(&screen, false, "1").map(|choice| choice.label), Some("Yes".into()));
        assert_eq!(offered(&screen, true, "2").map(|choice| choice.label), Some("No".into()));
        assert_eq!(offered(&screen, false, "3"), None);
        let reply: Vec<String> = ["Steps:", "1. Build", "2. Test"].map(String::from).to_vec();
        assert_eq!(offered(&reply, false, "1"), None);
    }
}
