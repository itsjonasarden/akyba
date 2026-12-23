//! How an assistant's conversation shows each message, the same on the Mac and the phone: what you
//! wrote, its answers, Akyba's own notes, and its cards (a digest, something urgent, a draft or a call
//! waiting for your yes, a rule it learned), with the buttons a card still has.

use std::fmt::Write as _;

use super::engine::Usage;
use super::held::{HeldCall, visible};
use super::noticing::{self, Answer};
use super::service::Act;
use super::telling::Link;
use super::thread::{Card, CardState, From, Message};

/// One message, as shown.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// What you wrote.
    You(String),
    /// Its answer, in Markdown.
    Answer(String),
    /// Akyba's own word: a run that failed, a reply that went.
    Note(String),
    /// The digest, in Markdown, and how many items your rules kept out.
    Digest { text: String, muted: usize },
    /// Something that couldn't wait.
    Urgent { title: String, why: String, source: String },
    /// What a job's look found, in its words: where it came from ("Slack · DM with Sam"), whether
    /// something waits for you, a link to each conversation, the message in Markdown, and the small
    /// things in a quiet line.
    Telling { source: String, place: String, needs_you: bool, links: Vec<Link>, text: String, also: String },
    /// A draft or a call that waits for you: the question, what it would send, and the buttons.
    Ask { question: String, body: Body, answers: Vec<(Act, &'static str)> },
    /// A draft or a call you answered: the question, what it would have sent, and what became of it.
    Answered { question: String, body: Body, outcome: &'static str },
    /// A rule or a fact it learned, and whether it can still be undone.
    Learned { text: String, memory: bool, undone: bool },
    /// A reminder that was set, and what became of it; none while it waits and can be undone.
    Reminder { text: String, outcome: Option<&'static str> },
    /// A job that was set, changed or stopped, or a level of its personality, and what became of that; none while it can be undone.
    Job { text: String, outcome: Option<&'static str> },
    /// What it noticed and asks to remember, line by line.
    Noticed { title: String, lines: Vec<NoticedLine>, all: &'static str },
}

/// A line of what it noticed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticedLine {
    pub id: String,
    pub text: String,
    /// What its yes says: a job is done, anything else remembered.
    pub yes: &'static str,
    /// What became of it; none while it can be answered.
    pub outcome: Option<&'static str>,
}

/// What a held draft or call would send.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// A reply's words, with what can't be seen in them written out.
    Reply(String),
    Call(HeldCall),
    /// Words of Akyba's own, that say what a yes means.
    Words(String),
}

/// How `message` shows.
#[must_use]
pub fn shape(message: &Message) -> Shape {
    let Some(card) = &message.card else {
        return match message.from {
            From::You => Shape::You(message.text.clone()),
            From::Assistant => Shape::Answer(message.text.clone()),
            From::Akyba => Shape::Note(message.text.clone()),
        };
    };
    // Put off for later still waits: it has its buttons until it's answered.
    let open = message.state.is_none_or(|state| state == CardState::Later);
    match card {
        Card::Brief { sections, muted } => Shape::Digest {
            text: if message.text.trim().is_empty() { listed(sections) } else { message.text.clone() },
            muted: *muted,
        },
        Card::Telling { source, from, links, needs_you, also } => {
            // The service as people call it: Slack, not the look's "Slack messages".
            let source = super::telling::service_name(source);
            let place = [source.as_str(), from.as_str()]
                .iter()
                .filter(|part| !part.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(" · ");
            // Only small things: their line is the message.
            let text = if message.text.trim() == also.trim() { String::new() } else { message.text.clone() };
            Shape::Telling { source, place, needs_you: *needs_you, links: links.clone(), text, also: also.clone() }
        }
        Card::Urgent { source, title, why } => {
            Shape::Urgent { title: title.clone(), why: why.clone(), source: source.clone() }
        }
        Card::Draft { to, text, .. } => {
            let question = if to.is_empty() {
                "Send this reply?".to_owned()
            } else {
                format!("Send this reply to {}?", visible(to))
            };
            asked(
                open,
                question,
                Body::Reply(visible(text)),
                vec![(Act::Send, "Send"), (Act::Edit, "Edit first"), (Act::Drop, "Drop")],
                message.state,
            )
        }
        Card::Approval { server, tool, arguments, .. } => {
            let call = HeldCall::new(server, tool, arguments);
            let answers = vec![(Act::Allow, "Allow"), (Act::Deny, "Deny")];
            asked(open, call.question.clone(), Body::Call(call), answers, message.state)
        }
        Card::Learned { text, memory, .. } => {
            Shape::Learned { text: text.clone(), memory: *memory, undone: message.state == Some(CardState::Undone) }
        }
        Card::Reminder { text, .. } => Shape::Reminder { text: text.clone(), outcome: message.state.map(outcome) },
        Card::Job { text, .. } | Card::Personality { text, .. } | Card::Commands { text, .. } => {
            let outcome = |state| if state == CardState::Dropped { "Changed since" } else { outcome(state) };
            Shape::Job { text: text.clone(), outcome: message.state.map(outcome) }
        }
        Card::Noticed { noticed } => Shape::Noticed {
            all: if noticed.iter().any(noticing::Noticed::is_job) { "Yes to all" } else { "Remember all" },
            title: noticing::title(noticed),
            lines: noticed
                .iter()
                .map(|one| NoticedLine {
                    id: one.id.clone(),
                    text: one.text.clone(),
                    yes: if one.is_job() { "Do it" } else { "Remember" },
                    outcome: match one.answer {
                        Some(Answer::Kept) => Some(if one.is_job() { "Set" } else { "Remembered" }),
                        Some(Answer::Refused) => Some("No"),
                        None => (!open).then_some("Expired"),
                    },
                })
                .collect(),
        },
        Card::Connect { name, .. } => {
            let question = format!("Switch on {}?", visible(name));
            let body = Body::Words("Reading is allowed, changes ask you first.".to_owned());
            let answers = vec![(Act::Allow, "Switch on"), (Act::Deny, "Not now")];
            match asked(open, question, body, answers, message.state) {
                Shape::Answered { question, body, outcome: "Allowed" } => {
                    Shape::Answered { question, body, outcome: "Switched on" }
                }
                Shape::Answered { question, body, .. } => Shape::Answered { question, body, outcome: "Not now" },
                open => open,
            }
        }
    }
}

fn asked(
    open: bool,
    question: String,
    body: Body,
    answers: Vec<(Act, &'static str)>,
    state: Option<CardState>,
) -> Shape {
    if open {
        Shape::Ask { question, body, answers }
    } else {
        Shape::Answered { question, body, outcome: state.map_or("", outcome) }
    }
}

/// What became of a card, in a word.
#[must_use]
pub fn outcome(state: CardState) -> &'static str {
    match state {
        CardState::Sent => "Sent",
        CardState::Dropped => "Dropped",
        CardState::Allowed => "Allowed",
        CardState::Denied => "Denied",
        CardState::Expired => "Expired",
        CardState::Undone => "Undone",
        CardState::Later => "Later",
        CardState::Failed => "Failed",
    }
}

/// A digest that came without words of its own: each source, and its items under it.
fn listed(sections: &[super::thread::BriefSection]) -> String {
    let mut text = String::new();
    for section in sections {
        if !text.is_empty() {
            text.push('\n');
        }
        let _ = writeln!(text, "**{}**", section.source);
        for item in &section.items {
            let _ = writeln!(text, "- {item}");
        }
    }
    text
}

/// A part of an answer as it's drawn: a heading line, or Markdown text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A line that heads what follows (`# Mail`, or `**Mail**` alone on its line): drawn as a
    /// name is, never heavier.
    Heading(String),
    /// Markdown, with its strong marks taken out: Akyba draws nothing heavier than a name, and
    /// Markdown's bold is heavier.
    Text(String),
}

/// An answer's Markdown in the parts it's drawn in: its heading lines on their own, and the text
/// between them with `**` and `__` taken out, except in code.
#[must_use]
pub fn blocks(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut text: Vec<String> = Vec::new();
    let mut fenced = false;
    let flush = |text: &mut Vec<String>, blocks: &mut Vec<Block>| {
        let joined = with_line_breaks(text);
        if !joined.trim().is_empty() {
            blocks.push(Block::Text(joined.trim_matches('\n').to_owned()));
        }
        text.clear();
    };
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            fenced = !fenced;
            text.push(line.to_owned());
            continue;
        }
        if fenced {
            text.push(line.to_owned());
            continue;
        }
        if let Some(heading) = heading_line(trimmed) {
            flush(&mut text, &mut blocks);
            blocks.push(Block::Heading(heading));
            continue;
        }
        text.push(unstrong(line));
    }
    flush(&mut text, &mut blocks);
    blocks
}

/// Lines joined so a line break is one when it's drawn, as it was written: Markdown takes a single one
/// for a space, which makes a poem or an address one paragraph. Code keeps its own.
fn with_line_breaks(lines: &[String]) -> String {
    let mut joined = String::new();
    let mut fenced = false;
    for (index, line) in lines.iter().enumerate() {
        let fence = line.trim_start().starts_with("```");
        fenced ^= fence;
        let goes_on = lines.get(index + 1).is_some_and(|next| !next.trim().is_empty());
        if fenced || fence || line.trim().is_empty() || !goes_on {
            joined.push_str(line);
        } else {
            // Two spaces at a line's end are Markdown's own line break.
            joined.push_str(line.trim_end());
            joined.push_str("  ");
        }
        if index + 1 < lines.len() {
            joined.push('\n');
        }
    }
    joined
}

/// The words of a heading line: `# Words` to `###### Words`, or a line that is all strong.
fn heading_line(line: &str) -> Option<String> {
    let hashes = line.chars().take_while(|letter| *letter == '#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        return Some(unstrong(line[hashes..].trim()));
    }
    for mark in ["**", "__"] {
        let inner = line
            .strip_prefix(mark)
            .and_then(|rest| rest.strip_suffix(mark).or_else(|| rest.strip_suffix(&format!("{mark}:"))));
        if let Some(inner) = inner.filter(|inner| !inner.is_empty() && !inner.contains(mark)) {
            return Some(inner.trim().to_owned());
        }
    }
    None
}

/// A line with its strong marks taken out, outside inline code.
fn unstrong(line: &str) -> String {
    line.split('`')
        .enumerate()
        .map(|(index, part)| if index % 2 == 1 { part.to_owned() } else { part.replace("**", "").replace("__", "") })
        .collect::<Vec<_>>()
        .join("`")
}

/// When a message came, as its heading says it: the time today, the day and time this week, the
/// date before that; `zone` is the person's clock.
#[must_use]
pub fn when<Tz: chrono::TimeZone>(at: i64, now: i64, zone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let (Some(at), Some(now)) = (zone.timestamp_opt(at, 0).single(), zone.timestamp_opt(now, 0).single()) else {
        return String::new();
    };
    let days = (now.date_naive() - at.date_naive()).num_days();
    match days {
        0 => at.format("%H:%M").to_string(),
        1 => at.format("Yesterday %H:%M").to_string(),
        2..=6 => at.format("%a %H:%M").to_string(),
        _ => at.format("%-d %b").to_string(),
    }
}

/// A kind of run as the person reads it, by its name in the run log.
#[must_use]
pub fn run_kind(kind: &str) -> &'static str {
    match kind {
        "triage" => "Sorting what came in",
        "chat" => "Answering you",
        "task" => "Its tasks",
        "telling" => "Telling what its jobs found",
        "digest" => "Digests",
        "status" => "Daily status",
        "notice" => "Its weekly question",
        _ => "Other runs",
    }
}

/// What runs used, in words: the tokens in and out, and the cost when the agent said.
#[must_use]
pub fn usage_words(usage: &Usage) -> String {
    let mut words = if let Some(each) = usage.input.checked_div(usage.runs) {
        let runs = if usage.runs == 1 { "1 run".to_owned() } else { format!("{} runs", usage.runs) };
        format!("{runs} · about {} tokens in each, {} out in all", tokens(each), tokens(usage.output))
    } else {
        format!("{} tokens in, {} out", tokens(usage.input), tokens(usage.output))
    };
    if let Some(cost) = usage.cost_usd {
        let _ = write!(words, " · ${cost:.2}");
    }
    words
}

/// A count of tokens, short: 950, 12.3k, 1.2M.
#[expect(clippy::cast_precision_loss, reason = "a count shown to one decimal")]
fn tokens(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{:.1}k", count as f64 / 1_000.),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

/// [`when`] on this Mac's clock.
#[must_use]
pub fn when_here(at: i64, now: i64) -> String {
    when(at, now, &chrono::Local)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::thread::BriefSection;
    use serde_json::json;

    fn message(from: From, text: &str, card: Option<Card>, state: Option<CardState>) -> Message {
        Message { id: 1, at: 0, from, text: text.to_owned(), card, state, reply_to: None }
    }

    #[test]
    fn when_says_less_the_nearer_it_was() {
        // Monday 21 December 2026, 15:00 UTC.
        let now = 1_797_865_200;
        assert_eq!(when(now - 3600, now, &chrono::Utc), "14:00");
        assert_eq!(when(now - 86_400, now, &chrono::Utc), "Yesterday 15:00");
        assert_eq!(when(now - 3 * 86_400, now, &chrono::Utc), "Fri 15:00");
        assert_eq!(when(now - 10 * 86_400, now, &chrono::Utc), "11 Dec");
    }

    #[test]
    fn headings_stand_alone_and_nothing_is_bold() {
        let answer =
            "Two things.\n\n**Mail**\n- **sam@example.com**: notes\n\n## Chat:\n- `a**b` stays\n\n```\n**kept**\n```";
        assert_eq!(
            blocks(answer),
            [
                Block::Text("Two things.".into()),
                Block::Heading("Mail".into()),
                Block::Text("- sam@example.com: notes".into()),
                Block::Heading("Chat:".into()),
                Block::Text("- `a**b` stays\n\n```\n**kept**\n```".into()),
            ]
        );
        assert_eq!(
            blocks("**Due:** today"),
            [Block::Text("Due: today".into())],
            "strong words in a line aren't a heading"
        );
    }

    /// A poem's lines stay lines; paragraphs, code and the end of the text are left as they were.
    #[test]
    fn a_single_line_break_stays_one() {
        let poem = "Snow on the sill,\nthe build is still.\n\nOne light, one key,\nand tea for me.";
        assert_eq!(
            blocks(poem),
            [Block::Text("Snow on the sill,  \nthe build is still.\n\nOne light, one key,  \nand tea for me.".into())]
        );
        let code = "Run:\n```sh\npnpm install\npnpm dev\n```\nThen look.";
        assert_eq!(blocks(code), [Block::Text("Run:  \n```sh\npnpm install\npnpm dev\n```\nThen look.".into())]);
    }

    #[test]
    fn usage_reads_short() {
        let usage = Usage { input: 12_345, cached: 10_000, output: 950, runs: 0, cost_usd: Some(0.0412) };
        assert_eq!(usage_words(&usage), "12.3k tokens in, 950 out · $0.04");
        assert_eq!(usage_words(&Usage { input: 2_500_000, ..Usage::default() }), "2.5M tokens in, 0 out");
        assert_eq!(run_kind("digest"), "Digests");
        let week = Usage { input: 400_000, output: 9_000, runs: 10, cost_usd: Some(3.72), ..Usage::default() };
        assert_eq!(usage_words(&week), "10 runs · about 40.0k tokens in each, 9.0k out in all · $3.72");
    }

    #[test]
    fn plain_messages_show_by_who_wrote_them() {
        assert_eq!(shape(&message(From::You, "Hi", None, None)), Shape::You("Hi".into()));
        assert_eq!(shape(&message(From::Assistant, "**Hi**", None, None)), Shape::Answer("**Hi**".into()));
        assert_eq!(shape(&message(From::Akyba, "The run failed.", None, None)), Shape::Note("The run failed.".into()));
    }

    #[test]
    fn a_draft_has_its_buttons_until_answered_and_after_later() {
        let draft = Card::Draft { action: 3, to: "sam@example.com".into(), text: "On it.".into() };
        let open = shape(&message(From::Assistant, "", Some(draft.clone()), None));
        let Shape::Ask { question, body, answers } = open else { panic!("{open:?}") };
        assert_eq!(question, "Send this reply to sam@example.com?");
        assert_eq!(body, Body::Reply("On it.".into()));
        assert_eq!(answers.iter().map(|(act, _)| *act).collect::<Vec<_>>(), [Act::Send, Act::Edit, Act::Drop]);
        assert!(matches!(
            shape(&message(From::Assistant, "", Some(draft.clone()), Some(CardState::Later))),
            Shape::Ask { .. }
        ));
        let sent = shape(&message(From::Assistant, "", Some(draft), Some(CardState::Sent)));
        assert!(matches!(sent, Shape::Answered { outcome: "Sent", .. }), "{sent:?}");
    }

    #[test]
    fn a_call_asks_with_its_arguments() {
        let call = Card::Approval {
            action: 4,
            server: "inbox".into(),
            tool: "archive".into(),
            arguments: json!({"id": "ABC-123"}),
            read_only: false,
        };
        let open = shape(&message(From::Assistant, "", Some(call.clone()), None));
        let Shape::Ask { question, body, answers } = open else { panic!("{open:?}") };
        assert_eq!(question, "Archive on Inbox?");
        let Body::Call(call_shown) = body else { panic!("{body:?}") };
        assert_eq!(call_shown.tool, "archive");
        assert!(call_shown.exact.contains("\"ABC-123\""));
        assert_eq!(answers.iter().map(|(act, _)| *act).collect::<Vec<_>>(), [Act::Allow, Act::Deny]);
        let denied = shape(&message(From::Assistant, "", Some(call), Some(CardState::Denied)));
        assert!(matches!(denied, Shape::Answered { outcome: "Denied", .. }));
        // A command on the Mac is asked of as one, with the command and its folder in rows.
        let command = Card::Approval {
            action: 5,
            server: "akyba".into(),
            tool: "run_command".into(),
            arguments: json!({"command": "docker system df", "folder": "~"}),
            read_only: false,
        };
        let Shape::Ask { question, body: Body::Call(call), .. } =
            shape(&message(From::Assistant, "", Some(command), None))
        else {
            panic!("a command waits")
        };
        assert_eq!((question.as_str(), call.inputs.len()), ("Run this command?", 2));
    }

    #[test]
    fn a_digest_without_words_lists_its_sources() {
        let sections = vec![
            BriefSection { source: "Mail".into(), items: vec!["Invoice from acme-web".into()] },
            BriefSection { source: "Chat".into(), items: vec!["ABC-123 is done".into(), "Lunch?".into()] },
        ];
        let brief = Card::Brief { sections, muted: 2 };
        assert_eq!(
            shape(&message(From::Assistant, " ", Some(brief.clone()), None)),
            Shape::Digest {
                text: "**Mail**\n- Invoice from acme-web\n\n**Chat**\n- ABC-123 is done\n- Lunch?\n".into(),
                muted: 2
            }
        );
        assert_eq!(
            shape(&message(From::Assistant, "Two things.", Some(brief), None)),
            Shape::Digest { text: "Two things.".into(), muted: 2 }
        );
    }

    #[test]
    fn a_learned_rule_can_be_undone_once() {
        let learned =
            Card::Learned { rule: "r1".into(), text: "Mail from acme-web is never urgent".into(), memory: false };
        assert!(matches!(
            shape(&message(From::Assistant, "", Some(learned.clone()), None)),
            Shape::Learned { undone: false, .. }
        ));
        assert!(matches!(
            shape(&message(From::Assistant, "", Some(learned), Some(CardState::Undone))),
            Shape::Learned { undone: true, .. }
        ));
    }

    #[test]
    fn what_it_noticed_says_what_a_yes_does() {
        let job = json!({"id": "n2", "text": "Mon at 09:00: my list", "keeps": "job", "why": "my list", "job": {
            "id": "", "what": "my list", "when": {"times": {"days": ["mon"], "at": "09:00"}}, "on": true, "from": "chat", "why": ""}});
        let fact = json!({"id": "n1", "text": "Reads on the train", "keeps": "fact", "why": "on the train"});
        let shown = |noticed: &[&serde_json::Value]| {
            let card = serde_json::from_value(json!({"kind": "noticed", "noticed": noticed})).expect("a card");
            let Shape::Noticed { title, lines, all } = shape(&message(From::Assistant, "", Some(card), None)) else {
                panic!("what it noticed")
            };
            (title, lines.iter().map(|line| line.yes).collect::<Vec<_>>(), all)
        };
        let title = "I noticed two things. Should I remember them?".to_owned();
        assert_eq!(shown(&[&fact, &job]), (title.clone(), vec!["Remember", "Do it"], "Yes to all"));
        assert_eq!(shown(&[&fact, &fact]), (title, vec!["Remember", "Remember"], "Remember all"));
        assert_eq!(shown(&[&job]).0, "I noticed one thing. Should I do it?");
    }
}
