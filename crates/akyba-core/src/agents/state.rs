//! What a terminal tab shows about the program in it, and how its name is read from the terminal
//! title. Matches `AgentStatus` in the design system.

use crate::program_status::ProgramStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentState {
    /// A plain shell; no agent reported anything.
    #[default]
    Shell,
    Idle,
    Working,
    NeedsYou,
    YourTurn,
    Error,
}

impl AgentState {
    /// States that ask for the user, and so light a pane up until it has been looked at.
    pub fn asks_for_you(self) -> bool {
        matches!(self, Self::NeedsYou | Self::YourTurn | Self::Error)
    }

    /// Where its pane goes when panes are sorted by state, lowest first: what needs you, then a
    /// finished turn, then work going on, then nothing at all.
    #[must_use]
    pub fn sort_rank(self) -> u8 {
        match self {
            Self::NeedsYou | Self::Error => 0,
            Self::YourTurn => 1,
            Self::Working => 2,
            Self::Idle | Self::Shell => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Shell => "Shell",
            Self::Idle => "Idle",
            Self::Working => "Working",
            Self::NeedsYou => "Needs you",
            Self::YourTurn => "Your turn",
            Self::Error => "Error",
        }
    }

    /// What the pane is, given what the agent last reported and whether its screen still shows it at
    /// work: a turn Claude calls done while its subagents or background agents keep going is still
    /// working, until the signs go. So is a Claude that reports nothing at all (no OSC 7501 and no
    /// hook reached Akyba, as a session in Code Mode was seen to), which would otherwise stay a grey
    /// shell while its spinner turns.
    #[must_use]
    pub fn on_screen(self, working_on_screen: bool) -> Self {
        if working_on_screen && matches!(self, Self::YourTurn | Self::Idle | Self::Shell) {
            Self::Working
        } else {
            self
        }
    }

    /// Maps Claude Code's OSC 7501 report to a tab state. Unknown future states read as working.
    pub fn from_program_status(status: &ProgramStatus) -> Self {
        match status.state.as_str() {
            "clear" => Self::Shell,
            "idle" => Self::Idle,
            "blocked" => Self::NeedsYou,
            "done" => Self::YourTurn,
            "error" => Self::Error,
            _ => Self::Working,
        }
    }
}

/// Whether you've looked at a pane since its agent's turn ended: green says a turn finished that
/// you haven't seen, so once you've clicked or typed in the pane its turn shows as idle (grey),
/// everywhere a state shows. Working, needing you or an error forgets the look: the next turn
/// that ends is green again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Looked(bool);

impl Looked {
    /// The state to show for `state`, what the agent is: your turn is idle once looked at. Any
    /// state but your turn or idle forgets the look.
    #[must_use]
    pub fn shown(&mut self, state: AgentState) -> AgentState {
        match state {
            AgentState::YourTurn if self.0 => AgentState::Idle,
            AgentState::YourTurn | AgentState::Idle => state,
            _ => {
                self.0 = false;
                state
            }
        }
    }

    /// You looked at the pane while its agent is `state`: a finished turn is seen. Whether that
    /// changes what it shows.
    pub fn look(&mut self, state: AgentState) -> bool {
        let fresh = state == AgentState::YourTurn && !self.0;
        if fresh {
            self.0 = true;
        }
        fresh
    }
}

/// Whether the bottom of an agent's screen shows it at work: the spinner line ("✻ Pondering… (12s ·
/// esc to interrupt)") or background tasks still running in the footer ("1 background task").
/// Claude reports its turn done when the main agent stops, though its subagents and background
/// tasks may keep going; these signs stay up until they finish. The footer's agent count ("← 1
/// agent") isn't one: Claude Code 2.1.346 shows it on a session idle at its prompt with nothing
/// running, so it would keep every pane working.
pub fn working_on_screen(screen: &[String]) -> bool {
    // Looked at on every batch of output: the signs are ASCII, so lines are compared without a
    // lowercased copy of each.
    crate::agents::choices::bottom(screen, WORKING_LINES).iter().any(|line| {
        contains_ignoring_case(line, "esc to interrupt") || counts_background_tasks(line) || is_spinner_line(line)
    })
}

/// Claude's spinner line as it first shows, before it adds its timer and "esc to interrupt": a
/// spinner glyph at the line's start, then one word and an ellipsis ("✻ Kerfuffling…"). A finished
/// turn's line ("✻ Worked for 5s") has none.
fn is_spinner_line(line: &str) -> bool {
    let mut chars = line.chars();
    let (Some(glyph), Some(' ')) = (chars.next(), chars.next()) else { return false };
    let rest = chars.as_str();
    let word = rest.split('…').next().unwrap_or_default();
    is_spinner(glyph) && rest.contains('…') && !word.is_empty() && word.chars().all(char::is_alphabetic)
}

/// How far up from the bottom the working signs are looked for: the spinner sits over the prompt's
/// box, a tip line, the model line and the footer, which can take nine lines.
pub const WORKING_LINES: usize = 12;

/// Whether a footer line counts background tasks still running: "1 background task".
fn counts_background_tasks(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let (mut first, mut second) = (words.next(), words.next());
    for third in words {
        if let (Some(count), Some(kind)) = (first, second)
            && count.chars().all(|c| c.is_ascii_digit())
            && kind.eq_ignore_ascii_case("background")
            && third.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("task"))
        {
            return true;
        }
        (first, second) = (second, Some(third));
    }
    false
}

/// Whether `line` has `words` (ASCII) in it, in any case.
fn contains_ignoring_case(line: &str, words: &str) -> bool {
    line.as_bytes().windows(words.len()).any(|window| window.eq_ignore_ascii_case(words.as_bytes()))
}

/// What Codex's terminal title (its default one) says it's doing: `⠋ thread | project` with a
/// turning spinner while it works, `[ ! ] Action Required | …` (blinking with `[ . ]`) while it
/// waits for an approval, the same without the spinner when it's idle. Codex reports no state of its
/// own, so a turn that ends is the spinner going away after it was working or waiting: your turn.
pub fn from_codex_title(title: &str, previous: AgentState) -> AgentState {
    // A dot in front while it listens to the microphone.
    let title = title.trim_start_matches('●').trim_start();
    if CODEX_ACTION_REQUIRED.iter().any(|prefix| title.starts_with(prefix)) {
        AgentState::NeedsYou
    } else if title.chars().next().is_some_and(is_braille) {
        AgentState::Working
    } else {
        match previous {
            AgentState::Working | AgentState::NeedsYou | AgentState::YourTurn => AgentState::YourTurn,
            AgentState::Error => AgentState::Error,
            AgentState::Shell | AgentState::Idle => AgentState::Idle,
        }
    }
}

/// The two phases of Codex's blinking "needs you" title.
const CODEX_ACTION_REQUIRED: [&str; 2] = ["[ ! ] Action Required", "[ . ] Action Required"];

fn is_braille(c: char) -> bool {
    ('\u{2801}'..='\u{28ff}').contains(&c)
}

/// A symbol an agent puts before its title and turns while it works (Claude Code's ◐ ◓ ◑ ◒, and
/// whatever it draws next): arrows, shapes, dingbats and other symbols, followed by a space. Words
/// and numbers stay, as do brackets and `#`.
fn is_title_mark(c: char, rest: &str) -> bool {
    ('\u{2190}'..='\u{2BFF}').contains(&c) && rest.starts_with(char::is_whitespace)
}

/// Spinner glyphs Claude Code may put in front of its terminal title.
fn is_spinner(c: char) -> bool {
    matches!(c, '·' | '✢' | '✳' | '✶' | '✻' | '✽' | '*') || is_braille(c)
}

/// A terminal title as a short tab name: Claude's session name, Codex's thread (or project) name,
/// or the shell's folder for titles like oh-my-zsh's `user@host: ~/some/path`. Only a `codex`
/// title is cut at its first ` | `: a session name of Claude's may hold one of its own.
pub fn tab_title(title: &str, codex: bool) -> Option<String> {
    let mut trimmed = title.trim();
    // Codex: `[ ! ] Action Required | thread | project`, `⠋ thread | project`.
    if codex {
        if let Some(prefix) = CODEX_ACTION_REQUIRED.iter().find(|prefix| trimmed.starts_with(*prefix)) {
            trimmed = trimmed[prefix.len()..].trim_start_matches([' ', '|']);
        }
        trimmed = trimmed.split(" | ").next().unwrap_or(trimmed);
    }
    if let Some(first) = trimmed.chars().next()
        && (is_spinner(first) || is_title_mark(first, &trimmed[first.len_utf8()..]))
    {
        trimmed = trimmed[first.len_utf8()..].trim_start();
    }
    if trimmed.is_empty() {
        return None;
    }
    if let Some((user_host, path)) = trimmed.split_once(':')
        && let Some((user, host)) = user_host.split_once('@')
        && !user.is_empty()
        && !host.is_empty()
        && !user_host.contains(char::is_whitespace)
    {
        let path = path.trim().trim_end_matches('/');
        let folder = path.rsplit('/').next().filter(|f| !f.is_empty()).unwrap_or(path);
        return (!folder.is_empty()).then(|| folder.to_owned());
    }
    Some(trimmed.to_owned())
}

/// A group's panes counted by state, as its line shows them: the most urgent first (an error,
/// needs you, your turn, working, then idle, which counts shells too), only states it has.
#[must_use]
pub fn group_counts(states: &[AgentState]) -> Vec<(AgentState, usize)> {
    [AgentState::Error, AgentState::NeedsYou, AgentState::YourTurn, AgentState::Working, AgentState::Idle]
        .into_iter()
        .map(|state| {
            let count = states
                .iter()
                .filter(|known| match state {
                    AgentState::Idle => matches!(known, AgentState::Idle | AgentState::Shell),
                    _ => **known == state,
                })
                .count();
            (state, count)
        })
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// How many digits the longest count among groups shown together has: each count gets that many
/// digit slots, so every state's mark lines up from row to row.
#[must_use]
pub fn count_digits<'a>(groups: impl IntoIterator<Item = &'a [AgentState]>) -> usize {
    groups.into_iter().flat_map(group_counts).map(|(_, count)| count.to_string().len()).max().unwrap_or(1)
}

/// What a pane last called you about, so a notification (and the needs-you sound) goes once per
/// change: an agent repeats its report while it waits (its message, its progress), and each repeat
/// mustn't post again. Cleared when the agent works again.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Called(Option<AgentState>);

impl Called {
    /// Hears the pane's state; true when it newly asks for you, or asks for something else now.
    pub fn heard(&mut self, now: AgentState) -> bool {
        if !now.asks_for_you() {
            self.0 = None;
            return false;
        }
        if self.0 == Some(now) {
            return false;
        }
        self.0 = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_puts_what_needs_you_first_and_nothing_last() {
        use AgentState::{Error, Idle, NeedsYou, Shell, Working, YourTurn};
        let mut states = [Idle, Working, YourTurn, Shell, Error, NeedsYou];
        states.sort_by_key(|state| state.sort_rank());
        assert_eq!(states, [Error, NeedsYou, YourTurn, Working, Idle, Shell], "equals keep their order");
    }

    #[test]
    fn a_finished_turn_is_green_until_looked_at_then_grey() {
        use AgentState::{Idle, Working, YourTurn};
        let mut looked = Looked::default();
        assert_eq!(looked.shown(Working), Working);
        assert_eq!(looked.shown(YourTurn), YourTurn, "finished and not seen: your turn");
        assert!(looked.look(YourTurn), "looking at it is news");
        assert_eq!(looked.shown(YourTurn), Idle, "seen: idle");
        assert!(!looked.look(YourTurn), "looking again changes nothing");
        assert_eq!(looked.shown(Idle), Idle);
        assert_eq!(looked.shown(YourTurn), Idle, "the same turn reported again stays seen");
        assert_eq!(looked.shown(Working), Working, "working again is blue");
        assert_eq!(looked.shown(YourTurn), YourTurn, "the next turn that ends is green again");
    }

    #[test]
    fn needing_you_stays_until_answered_however_often_looked_at() {
        use AgentState::{Error, Idle, NeedsYou, YourTurn};
        let mut looked = Looked::default();
        assert!(!looked.look(NeedsYou), "looking doesn't answer a question");
        assert_eq!(looked.shown(NeedsYou), NeedsYou);
        assert!(!looked.look(Error));
        assert_eq!(looked.shown(Error), Error);
        // A look at a finished turn, then a question: the turn after it is news again.
        looked.look(YourTurn);
        assert_eq!(looked.shown(YourTurn), Idle);
        assert_eq!(looked.shown(NeedsYou), NeedsYou);
        assert_eq!(looked.shown(YourTurn), YourTurn);
    }

    #[test]
    fn groups_count_their_states_and_share_a_width() {
        use AgentState::{Error, Idle, NeedsYou, Shell, Working};
        assert_eq!(group_counts(&[Working, Shell, Idle, NeedsYou, Working]), [(NeedsYou, 1), (Working, 2), (Idle, 2)]);
        assert_eq!(group_counts(&[]), []);
        let many = [Idle; 12];
        assert_eq!(count_digits([&[Error][..], &many[..]]), 2, "a 12 anywhere widens every row");
        assert_eq!(count_digits([&[Error, Idle][..]]), 1);
        assert_eq!(count_digits(std::iter::empty::<&[AgentState]>()), 1);
    }

    #[test]
    fn a_pane_calls_once_per_change_not_per_report() {
        let mut called = Called::default();
        assert!(called.heard(AgentState::NeedsYou), "it starts waiting: say so");
        assert!(!called.heard(AgentState::NeedsYou), "the same report again: quiet");
        assert!(!called.heard(AgentState::NeedsYou));
        assert!(called.heard(AgentState::YourTurn), "it asks for something else now");
        assert!(!called.heard(AgentState::Working), "working calls for nothing");
        assert!(called.heard(AgentState::YourTurn), "after working, done again is news");
        assert!(!called.heard(AgentState::Idle));
        assert!(called.heard(AgentState::Error));
    }

    fn state(name: &str) -> AgentState {
        AgentState::from_program_status(&ProgramStatus { state: name.into(), ..Default::default() })
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    #[test]
    fn background_agents_keep_a_finished_turn_working() {
        let spinner = lines(
            "⏺ I've started two agents on the tests.\n\n✻ Waiting for agents… (1m 12s · ↓ 2.4k tokens · esc to interrupt)\n\n╭──────────╮\n│ > │\n╰──────────╯\n  ⏵⏵ accept edits on (shift+tab to cycle)",
        );
        let tasks = lines("╭──────────╮\n│ > │\n╰──────────╯\n  1 background task · ↓ to view");
        let finished =
            lines("⏺ Done: the cart rounds VAT to cents.\n\n╭──────────╮\n│ > │\n╰──────────╯\n  ? for shortcuts");
        for screen in [&spinner, &tasks] {
            assert!(working_on_screen(screen));
            assert_eq!(AgentState::YourTurn.on_screen(working_on_screen(screen)), AgentState::Working);
        }
        assert!(!working_on_screen(&finished));
        assert_eq!(AgentState::YourTurn.on_screen(working_on_screen(&finished)), AgentState::YourTurn);
        assert_eq!(AgentState::NeedsYou.on_screen(true), AgentState::NeedsYou, "a question still needs you");
        assert_eq!(AgentState::Error.on_screen(true), AgentState::Error);
    }

    #[test]
    fn a_turn_woken_by_a_task_shows_working_from_its_first_spinner() {
        // Claude Code 2.1.346 starting a turn a background task woke, as it draws itself.
        let starting = lines(concat!(
            "✻ Kerfuffling…\n",
            "  ⎿ \u{a0}Tip: Use git worktrees to run multiple Claude sessions in parallel.\n",
            "────────────────────────────────────────\n",
            "❯\n",
            "────────────────────────────────────────\n",
            "  Opus 5.5  ·  █░░░░░░░░░░░ 5%\n",
            "  ⏵⏵ auto mode on (shift+tab to cycle)",
        ));
        assert!(working_on_screen(&starting));
        let finished = lines("✻ Worked for 5s · done 7:52 PM\n❯\n  ⏵⏵ auto mode on (shift+tab to cycle)");
        assert!(!working_on_screen(&finished));
        assert!(!is_spinner_line("✻ Two words…"));
        assert!(is_spinner_line("✳ Waddling… (12s · esc to interrupt)"));
    }

    #[test]
    fn a_claude_that_reports_nothing_still_shows_it_works() {
        // Claude Code 2.1.346 in Code Mode at work, with no state report reaching Akyba.
        let working = lines(concat!(
            "✻ Waddling… (1m 4s · ↓ 3.1k tokens · thinking · esc to interrupt)\n",
            "\n",
            "────────────────────────────────────────\n",
            "❯ \n",
            "────────────────────────────────────────\n",
            "  Code Mode (experimental) is on\n",
            "  ⏵⏵ bypass permissions on (shift+tab to cycle) · ← 1 agent",
        ));
        assert!(working_on_screen(&working));
        assert_eq!(AgentState::Shell.on_screen(working_on_screen(&working)), AgentState::Working);
        let shell = lines("~/code/acme-web main\n❯ ls\nREADME.md  src\n❯ ");
        assert_eq!(AgentState::Shell.on_screen(working_on_screen(&shell)), AgentState::Shell);
    }

    #[test]
    fn the_footers_agent_count_doesnt_keep_an_idle_session_working() {
        // Claude Code 2.1.346 idle at its prompt, nothing running, as it draws itself.
        let idle = lines(concat!(
            "                                                            ◐ medium · /effort\n",
            "────────────────────────────────────────\n",
            "❯\u{a0}Try \"write a test for <filepath>\"\n",
            "────────────────────────────────────────\n",
            "  Opus 5.5\n",
            "  ⏵⏵ auto mode on (shift+tab to cycle) · ← 1 agent",
        ));
        assert!(!working_on_screen(&idle));
        assert_eq!(AgentState::Idle.on_screen(working_on_screen(&idle)), AgentState::Idle);
        assert_eq!(AgentState::YourTurn.on_screen(working_on_screen(&idle)), AgentState::YourTurn);
    }

    #[test]
    fn the_blank_rows_under_an_inline_screen_dont_hide_the_spinner() {
        let mut screen = lines("✻ Waiting for agents… (12s · esc to interrupt)\n> ");
        screen.extend(std::iter::repeat_n(String::new(), 40));
        assert!(working_on_screen(&screen));
    }

    #[test]
    fn signs_far_up_the_screen_or_in_prose_dont_count() {
        let old = lines("✻ Thinking… (esc to interrupt)\n1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n> ");
        assert!(!working_on_screen(&old), "only the bottom of the screen");
        assert!(!working_on_screen(&lines("We could run 2 agents on this.\n> ")));
    }

    #[test]
    fn maps_program_status_to_tab_states() {
        assert_eq!(state("idle"), AgentState::Idle);
        assert_eq!(state("working"), AgentState::Working);
        assert_eq!(state("blocked"), AgentState::NeedsYou);
        assert_eq!(state("done"), AgentState::YourTurn);
        assert_eq!(state("clear"), AgentState::Shell);
        assert_eq!(state("error"), AgentState::Error);
        assert_eq!(state("something-new"), AgentState::Working);
    }

    #[test]
    fn keeps_a_claude_session_name() {
        assert_eq!(tab_title("ABC-236", false).as_deref(), Some("ABC-236"));
    }

    #[test]
    fn drops_a_leading_spinner_glyph() {
        assert_eq!(tab_title("✳ ABC-236", false).as_deref(), Some("ABC-236"));
        for mark in ['◐', '◓', '◑', '◒', '●', '⏺'] {
            assert_eq!(tab_title(&format!("{mark} acme web"), false).as_deref(), Some("acme web"));
        }
        assert_eq!(tab_title("→next", false).as_deref(), Some("→next"), "a mark without a space is part of the name");
        assert_eq!(tab_title("#241 review", false).as_deref(), Some("#241 review"));
    }

    #[test]
    fn turns_a_shell_prompt_title_into_its_folder() {
        assert_eq!(tab_title("dev@Mac: ~/Code/acme-app", false).as_deref(), Some("acme-app"));
        assert_eq!(tab_title("sam@Mac:~", false).as_deref(), Some("~"));
    }

    #[test]
    fn reads_what_codex_does_from_its_title() {
        use AgentState::{Idle, NeedsYou, Working, YourTurn};
        assert_eq!(from_codex_title("acme-web", AgentState::Shell), Idle, "just started");
        assert_eq!(from_codex_title("⠋ fix-login | acme-web", Idle), Working);
        assert_eq!(from_codex_title("[ ! ] Action Required | fix-login | acme-web", Working), NeedsYou);
        assert_eq!(from_codex_title("[ . ] Action Required | fix-login | acme-web", NeedsYou), NeedsYou);
        assert_eq!(from_codex_title("⠹ fix-login | acme-web", NeedsYou), Working, "approved");
        assert_eq!(from_codex_title("fix-login | acme-web", Working), YourTurn, "the turn ended");
        assert_eq!(from_codex_title("fix-login | acme-web", YourTurn), YourTurn);
        assert_eq!(from_codex_title("● ⠋ fix-login", Idle), Working, "listening");
    }

    #[test]
    fn names_a_codex_tab_after_its_thread() {
        assert_eq!(tab_title("⠋ fix-login | acme-web", true).as_deref(), Some("fix-login"));
        assert_eq!(tab_title("[ ! ] Action Required | fix-login | acme-web", true).as_deref(), Some("fix-login"));
        assert_eq!(tab_title("acme-web", true).as_deref(), Some("acme-web"));
    }

    #[test]
    fn keeps_a_claude_session_name_whole() {
        let name = "ABC | Import the bank statements";
        assert_eq!(tab_title(&format!("✳ {name}"), false).as_deref(), Some(name));
    }

    #[test]
    fn gives_nothing_for_an_empty_title() {
        assert_eq!(tab_title("   ", false), None);
    }
}
