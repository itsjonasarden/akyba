//! The numbered answers an agent offers on its screen ("1. Yes", "2. Yes, and don't ask again for
//! pnpm db:*", "3. No"), read so a phone can show them in the agent's own words and order. Claude
//! Code and Codex both draw their permission and question prompts this way; a key hint after an
//! answer ("(y)", "(esc)") is the key that picks it, else its number does. A few prompts (Claude's
//! "trust this folder?") list their answers without numbers; those are picked by moving the cursor.

/// One answer, and the key that picks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// What to type: a number, a letter from the hint, or `esc`; `pick:2` for the second answer of a
    /// list without numbers.
    pub key: String,
    pub label: String,
    /// For a list with a cursor: how many answers down (up, when negative) this one is from the
    /// cursor, as the screen it was read from shows it. It's picked by moving there and pressing
    /// Return, as a person does: some lists only highlight an answer when its number is typed
    /// (Codex's "Trust this folder?").
    pub moves: Option<i32>,
}

impl Choice {
    /// The bytes that pick it in the terminal.
    pub fn bytes(&self) -> Vec<u8> {
        if self.key.eq_ignore_ascii_case("esc") {
            return vec![0x1b];
        }
        if let Some(moves) = self.moves {
            let arrow: &[u8] = if moves < 0 { b"\x1b[A" } else { b"\x1b[B" };
            let mut bytes = arrow.repeat(moves.unsigned_abs() as usize);
            bytes.push(b'\r');
            return bytes;
        }
        self.key.as_bytes().to_vec()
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
        found.push(Choice { key: hint.unwrap_or_else(|| number.to_string()), label, moves: None });
    }
    if found.len() >= 2 { found } else { best }
}

/// The answer a phone picked, if the screen still offers it: from the answers on screen while the
/// agent waits for the user, or from Claude's selector when no hook said it waits (a hook asking
/// to confirm a command, a question, a plan to approve), which is how the phone was shown them.
pub fn offered(screen: &[String], waiting: bool, key: &str) -> Option<Choice> {
    // A list with a cursor first, picked by moving to the answer; else the answers alone, by key.
    let with_cursor = selector(screen).map(|(_, found)| found).unwrap_or_default();
    let on_screen = if with_cursor.is_empty() && waiting { choices(screen) } else { with_cursor };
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
    let Some((&first, _)) = run.split_first() else { return unnumbered(bottom) };
    if !run.iter().any(|&at| on_cursor(&bottom[at])) {
        return None;
    }
    let mut found = choices(&bottom[first..]);
    if found.len() < 2 {
        return None;
    }
    // Where the cursor is among the answers, so each can be reached from it.
    if found.len() == run.len()
        && let Some(cursor) = run.iter().position(|&at| on_cursor(&bottom[at]))
        && let Ok(cursor) = i32::try_from(cursor)
    {
        for (index, choice) in (0..).zip(found.iter_mut()) {
            choice.moves = Some(index - cursor);
        }
    }
    let above = bottom[..first].iter().rev().map(|line| unboxed(line)).find(|line| !line.is_empty());
    let question = above.filter(|line| line.ends_with('?')).unwrap_or_default().to_owned();
    Some((question, found))
}

/// A list of answers without numbers, as Claude Code asks whether to trust a folder: "❯ No, exit"
/// over "  Yes, I trust this folder", the key hint under it. It counts only with that hint ("enter to
/// confirm", or Antigravity's "enter Select" under its model picker), so the ❯ of the prompt where
/// you type never does. No question is read for it. A notice that typing goes past ("type to
/// continue", as Codex offers its yearly recap) asks nothing: a message sent from the phone dismisses it.
fn unnumbered(bottom: &[String]) -> Option<(String, Vec<Choice>)> {
    let hint = bottom.iter().rposition(|line| {
        let line = line.to_lowercase();
        line.contains("enter to")
            || line.contains("to confirm")
            || line.contains("to select")
            || (line.contains("enter") && ["confirm", "continue", "select"].iter().any(|word| line.contains(word)))
    })?;
    if bottom[hint].to_lowercase().contains("type to continue") {
        return None;
    }
    let cursor = bottom[..hint].iter().rposition(|line| on_cursor(line))?;
    // The answers: the lines around the cursor, up to a blank line on either side.
    let start = bottom[..cursor].iter().rposition(|line| unboxed(line).is_empty()).map_or(0, |at| at + 1);
    let end = bottom[cursor..hint].iter().position(|line| unboxed(line).is_empty()).map_or(hint, |at| cursor + at);
    let labels: Vec<&str> =
        bottom[start..end].iter().map(|line| unboxed(line).trim_start_matches(['❯', '›', '>']).trim()).collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty() || numbered(label).is_some()) {
        return None;
    }
    let at = i32::try_from(cursor - start).ok()?;
    let choices = (0..)
        .zip(&labels)
        .map(|(index, label): (i32, _)| Choice {
            key: format!("pick:{}", index + 1),
            label: (*label).to_owned(),
            moves: Some(index - at),
        })
        .collect();
    Some((String::new(), choices))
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

/// Whether the selector's cursor is on this line: `❯ 2. No` (Claude Code), `› 1. Yes` (Codex),
/// `> Yes` (Antigravity).
fn on_cursor(line: &str) -> bool {
    unboxed(line).starts_with(['❯', '›', '>'])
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
pub(crate) mod tests {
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
                Choice { key: "1".into(), label: "Yes".into(), moves: None },
                Choice {
                    key: "2".into(),
                    label: "Yes, and don't ask again for pnpm db:* commands in /code/acme-web".into(),
                    moves: None,
                },
                Choice { key: "esc".into(), label: "No, and tell Claude what to do differently".into(), moves: None },
            ]
        );
        assert_eq!(found[2].bytes(), vec![0x1b]);
    }

    #[test]
    fn finds_the_folder_trust_question_and_moves_to_an_answer() {
        let trust = screen(
            "Accessing workspace:\n\n/code/acme-web\n\nQuick safety check: Is this a project you created or one you trust?\n\nSecurity guide\n\n❯ No, exit\n  Yes, I trust this folder\n\nenter to confirm · esc to cancel",
        );
        let (_, found) = selector(&trust).expect("the trust question");
        let labels: Vec<&str> = found.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["No, exit", "Yes, I trust this folder"]);
        assert_eq!(found[1].key, "pick:2");
        assert_eq!(found[1].bytes(), b"\x1b[B\r");
        assert_eq!(found[0].bytes(), b"\r");
        assert_eq!(offered(&trust, true, "pick:2").map(|choice| choice.bytes()), Some(b"\x1b[B\r".to_vec()));
        // With the cursor on the second answer, the first is one line up.
        let moved =
            screen("❯ placeholder\n\n  No, exit\n❯ Yes, I trust this folder\n\nenter to confirm · esc to cancel");
        assert_eq!(selector(&moved).expect("the trust question").1[0].bytes(), b"\x1b[A\r");
        // The prompt where you type has a ❯ too, and no key hint under it.
        assert!(selector(&screen("╭────╮\n│ ❯ fix the badge │\n╰────╯\n  ? for shortcuts")).is_none());
    }

    #[test]
    fn finds_antigravitys_trust_question() {
        let (_, found) = selector(&screen(
            "Do you trust the contents of this project?\n\nAntigravity CLI requires permission to read, edit, and execute files here.\n\n> Yes, I trust this folder\n  No, exit\n\n  ↑/↓ Navigate · enter Confirm",
        ))
        .expect("Antigravity's question");
        let labels: Vec<&str> = found.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["Yes, I trust this folder", "No, exit"]);
        assert_eq!(found[0].bytes(), b"\r");
        // Its prompt, where you type, isn't one.
        assert!(selector(&screen("> Auto mode: edits & safe commands auto-approved\n\n? for shortcuts")).is_none());
    }

    #[test]
    fn finds_codexs_question_with_its_own_cursor() {
        let (_, found) = selector(&screen(
            "You are in /code/acme-web\n\nDo you trust the contents of this directory?\n\n› 1. Yes, continue\n  2. No, quit\n\n  Press enter to continue",
        ))
        .expect("Codex's question");
        let labels: Vec<&str> = found.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["Yes, continue", "No, quit"]);
        assert_eq!(found[0].key, "1");
        // Typing 1 only highlights it there: Return confirms, from where the cursor is.
        assert_eq!(found[0].bytes(), b"\r");
        assert_eq!(found[1].bytes(), b"\x1b[B\r");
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

    /// Each agent's `/model` picker as it draws it at 100 columns, the model in use marked.
    pub(crate) const CLAUDE_MODEL_PICKER: &str = "  Select model
  Your pick is the default for new sessions. For other models, use --model.

    1.  Default (recommended)  Opus 5.5 · For complex work and everyday tasks
  ❯ 2.  Opus 5.5 ✔             For complex work and everyday tasks
    3.  Fable 5.2              For your toughest challenges
    4.  Sonnet 5.5             Most efficient for simpler tasks
    5.  Haiku 5.5              Fastest for quick answers
    ▸   More models

  ◐ Medium effort (default) ←/→ to adjust

  ↑/↓ to navigate · s to use this session only · enter to save · esc to cancel";
    pub(crate) const CODEX_MODEL_PICKER: &str = "  Select Model and Effort


  1. GPT-6.3-Astra          Our most capable and intuitive model.
  2. GPT-6.2-Astra          Previous generation model for complex coding and professional work.
› 3. GPT-6.2-Sol (current)  Fast, go-to model for coding and everyday work.
  4. GPT-6.1 Terra          Efficient model that excels at visual understanding and computer use.
  5. GPT-6.1-Sol            Previous generation model for coding and everyday work.
↓
  enter select · esc back";
    /// Codex asks for the reasoning level next, the one in use marked again.
    pub(crate) const CODEX_EFFORT_PICKER: &str = "  Select Reasoning Level for GPT-6.2-Sol


  1. Low (default)     Fast responses with lighter reasoning
› 2. Medium (current)  Balances speed and reasoning depth for everyday tasks
  3. High              Greater reasoning depth for complex problems
  4. Extra high        Extra high reasoning depth for complex problems

  enter default · s session · esc back";
    pub(crate) const ANTIGRAVITY_MODEL_PICKER: &str = "Switch Model

  Search:
          ────────────────────

> Gemini Helium     (current)
  Gemini Hydrogen
  Claude Opus 5.5
  Claude Sonnet 5.5

  Effort  ◂      ●━━━━━━━━━━●━━━━━━━━━━◉──────────○      ▸
                low      medium      high       xhigh

Keyboard: ↑/↓ Navigate  ←/→ Effort  enter Select  esc Go Back

                                                                         auto · Gemini Helium · high";

    #[test]
    fn reads_every_agents_model_picker_and_the_model_in_use() {
        for (agent, picker, count, current) in [
            ("Claude Code", CLAUDE_MODEL_PICKER, 5, 1),
            ("Codex", CODEX_MODEL_PICKER, 5, 2),
            ("Codex's reasoning level", CODEX_EFFORT_PICKER, 4, 1),
            ("Antigravity", ANTIGRAVITY_MODEL_PICKER, 4, 0),
        ] {
            let (_, found) = selector(&screen(picker)).unwrap_or_else(|| panic!("{agent}'s picker"));
            assert_eq!(found.len(), count, "{agent}: {found:?}");
            let in_use = found
                .iter()
                .position(|choice| choice.label.contains('✔') || choice.label.contains("(current)"))
                .unwrap_or_else(|| panic!("{agent} marks the model in use"));
            assert_eq!(in_use, current, "{agent}");
            // The cursor starts on it, so picking it is Return alone: nothing changes.
            assert_eq!(found[in_use].bytes(), b"\r", "{agent}");
        }
        // Codex's notice under its prompt, which typing goes past, asks nothing.
        let recap = "  Your 2026 Codex Recap\n\n› Watch now\n  Don’t ask again for 2026\n\n  ↑↓ choose · enter select · esc dismiss · type to continue\n\n› Ask Codex to do anything\n  GPT-6.2-Sol medium · /code/acme-web";
        assert!(selector(&screen(recap)).is_none());
        // Without its key hint, Antigravity's list is no picker: its prompt has a > too.
        let without_hint = ANTIGRAVITY_MODEL_PICKER.replace("enter Select", "");
        assert!(selector(&screen(&without_hint)).is_none());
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
