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
    fn takes_the_last_list_and_ignores_what_isnt_one() {
        assert_eq!(choices(&screen("1. only one\nsome text")), []);
        assert_eq!(choices(&screen("Step 1 of 3\n2025. a year")), []);
        let found = choices(&screen("1. old\n2. list\n\n1. Yes\n2. No"));
        assert_eq!(found.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Yes", "No"]);
    }
}
