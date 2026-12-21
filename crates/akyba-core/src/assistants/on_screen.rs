//! Which assistants stand on screen, and why: each always, when it has something for you, or never,
//! as you chose. What one has to say shows by itself in a small bubble until you've read it or put
//! it away; what waits for your yes keeps its assistant there until it's answered. The same for
//! every agent that runs one: it's all read from the assistant's thread.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::NotifyPolicy;
use super::schedule;
use super::shape::{self, Block, Body, Shape};
use super::thread::{Card, CardState, From, Message};

/// When an assistant stands on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Always,
    /// It comes with its bubble, and leaves once you've put that away and nothing waits for a yes.
    #[default]
    HasSomething,
    /// Only while you have its chat open, as a click on its notification does.
    Never,
}

impl When {
    /// In the order they're offered.
    pub const ALL: [Self; 3] = [Self::Always, Self::HasSomething, Self::Never];

    #[must_use]
    pub fn words(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::HasSomething => "When it has something",
            Self::Never => "Never",
        }
    }
}

/// What's kept of one assistant on screen.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub when: When,
    /// Where it was put down (its top left, in points from the window's), or `None` for its place in
    /// the corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<[f32; 2]>,
    /// The newest message there was when its bubble was put away.
    pub put_away: u64,
}

/// Every assistant's, by its id, as `assistants-on-screen.json` holds them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OnScreen {
    /// The one that stood in the corner before there was a choice has been taken over.
    pub settled: bool,
    pub assistants: BTreeMap<String, Kept>,
}

impl OnScreen {
    /// An assistant's, as it starts when nothing was chosen for it.
    #[must_use]
    pub fn of(&self, id: &str) -> Kept {
        self.assistants.get(id).cloned().unwrap_or_default()
    }

    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Kept)) {
        change(self.assistants.entry(id.to_owned()).or_default());
    }

    /// Takes over the one assistant that stood in the corner before each had a choice: `shown` while
    /// it's among `ids`, else the first, as the corner had it, where it was put down (`spot`). It
    /// stays, always. Waits until there are assistants; true when this did it.
    pub fn settle(&mut self, shown: Option<&str>, spot: Option<[f32; 2]>, ids: &[String]) -> bool {
        if self.settled {
            return false;
        }
        let Some(standing) = ids.iter().find(|id| Some(id.as_str()) == shown).or_else(|| ids.first()) else {
            return false;
        };
        self.change(standing, |kept| {
            kept.when = When::Always;
            kept.spot = spot;
        });
        self.settled = true;
        true
    }
}

/// What a message is to you, for whether it may show by itself; what matters most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A reply or a call that waits for your yes.
    Held,
    /// News that couldn't wait, or a reminder at its time.
    Urgent,
    /// The answer to what you wrote.
    Answer,
    /// Anything else it says on its own: a digest, a status, a note.
    News,
}

impl Kind {
    /// Whether its bubble shows even where there's no clear place for it.
    #[must_use]
    pub fn cannot_wait(self) -> bool {
        matches!(self, Self::Held | Self::Urgent)
    }
}

/// How many lines of words a bubble shows before it cuts them.
pub const BUBBLE_LINES: usize = 3;

/// How many lines each of a bubble's texts gets, of the `needs` they wrap to: the first all it needs
/// while the second has a line, and any after them only what's left, so none is cut to fit another in.
#[must_use]
pub fn share(needs: &[usize]) -> Vec<usize> {
    let mut left = BUBBLE_LINES;
    let shares = needs.iter().enumerate().map(|(index, need)| {
        let kept = usize::from(index == 0 && needs.len() > 1);
        let lines = (*need).min(left - kept);
        left -= lines;
        lines
    });
    shares.take_while(|lines| *lines > 0).collect()
}

/// One message, as a bubble shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub message: u64,
    pub kind: Kind,
    /// Its first texts, as many as a bubble has lines, plain, each wrapped as [`share`] has it.
    pub lines: Vec<String>,
}

/// What an assistant's thread has for you now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Said {
    /// The newest message's id.
    pub newest: u64,
    /// What's unread or waits for a yes, oldest first.
    pub words: Vec<Words>,
    /// You wrote, and it hasn't answered yet.
    pub asked: bool,
    /// It's in its quiet hours.
    pub quiet: bool,
    /// It isn't paused.
    pub on: bool,
}

impl Said {
    /// Something waits for a yes.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.words.iter().any(|words| words.kind == Kind::Held)
    }

    /// What its bubble shows: what waits for a yes first, then what couldn't wait, then the newest,
    /// of what came since the bubble was last put away. In its quiet hours only what notifies then
    /// shows, and nothing of its own while it's paused; an answer you asked for always does.
    #[must_use]
    pub fn bubble(&self, put_away: u64) -> Option<&Words> {
        let may = |words: &&Words| match words.kind {
            Kind::Held | Kind::Answer => true,
            Kind::Urgent => self.on,
            Kind::News => self.on && !self.quiet,
        };
        let rank = |words: &&Words| match words.kind {
            Kind::Held => (2, words.message),
            Kind::Urgent => (1, words.message),
            Kind::Answer | Kind::News => (0, words.message),
        };
        self.words.iter().filter(|words| words.message > put_away).filter(may).max_by_key(rank)
    }
}

/// Whether an assistant is in its quiet hours, by this Mac's clock.
#[must_use]
pub fn quiet_now(notify: &NotifyPolicy) -> bool {
    schedule::is_quiet(notify.quiet_hours.as_ref(), &chrono::Local::now())
}

/// Reads what a thread has for you: `unread` is how many of its newest messages that aren't yours
/// you haven't seen.
#[must_use]
pub fn said(messages: &[Message], unread: usize, on: bool, quiet: bool) -> Said {
    let theirs = messages.iter().filter(|message| message.from != From::You).count();
    let mut seen = theirs.saturating_sub(unread);
    let mut words = Vec::new();
    for message in messages.iter().filter(|message| message.from != From::You) {
        let read = seen > 0;
        seen = seen.saturating_sub(1);
        if let Some(kind) = kind(message, messages, read) {
            words.push(Words { message: message.id, kind, lines: lines(message) });
        }
    }
    let yours = messages.iter().rev().find(|message| message.from == From::You);
    let asked = yours.is_some_and(|yours| !messages.iter().any(|message| message.reply_to == Some(yours.id)));
    Said { newest: messages.last().map_or(0, |message| message.id), words, asked, quiet, on }
}

/// What `message` of `thread` is to you now; `None` when there's nothing left to say of it.
fn kind(message: &Message, thread: &[Message], read: bool) -> Option<Kind> {
    // A reminder that came answers the line that said it was set.
    let reminds = || {
        let answered = message.reply_to.and_then(|id| thread.iter().find(|before| before.id == id));
        answered.is_some_and(|line| matches!(line.card, Some(Card::Reminder { .. })))
    };
    match &message.card {
        // Put off for later still waits, as its card has it.
        Some(Card::Draft { .. } | Card::Approval { .. } | Card::Connect { .. }) => {
            message.state.is_none_or(|state| state == CardState::Later).then_some(Kind::Held)
        }
        _ if read => None,
        // They come with the answer to the words they're from, which says more.
        Some(Card::Learned { .. } | Card::Reminder { .. } | Card::Job { .. } | Card::Personality { .. }) => None,
        Some(Card::Urgent { .. }) => Some(Kind::Urgent),
        _ if reminds() => Some(Kind::Urgent),
        _ if message.reply_to.is_some() => Some(Kind::Answer),
        _ => Some(Kind::News),
    }
}

/// A message's first lines, plain: what's asked and what it would send, a headline and why, or
/// the words themselves.
fn lines(message: &Message) -> Vec<String> {
    let texts = match shape::shape(message) {
        Shape::Ask { question, body: Body::Reply(words), .. } => vec![question, words],
        Shape::Ask { question, .. } => vec![question],
        Shape::Urgent { title, why, .. } => vec![title, why],
        Shape::Digest { text, .. } | Shape::Answer(text) | Shape::Note(text) => {
            // What it says, past the headings over it.
            let blocks = shape::blocks(&text);
            let said = blocks.iter().filter_map(|block| match block {
                Block::Text(text) => Some(text),
                Block::Heading(_) => None,
            });
            let said: Vec<String> = said.flat_map(|text| text.lines()).map(str::to_owned).collect();
            if said.is_empty() { text.lines().map(str::to_owned).collect() } else { said }
        }
        Shape::Noticed { title, lines, .. } => {
            std::iter::once(title).chain(lines.into_iter().map(|line| line.text)).collect()
        }
        Shape::You(_)
        | Shape::Answered { .. }
        | Shape::Learned { .. }
        | Shape::Reminder { .. }
        | Shape::Job { .. } => Vec::new(),
    };
    texts.iter().map(|text| plain(text)).filter(|text| !text.is_empty()).take(BUBBLE_LINES).collect()
}

/// A line of Markdown without its marks: a heading's, a list's, a quote's, strong and code.
fn plain(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let line = line.trim_start_matches(['#', '>']).trim_start();
    let line = ["- [ ] ", "- [x] ", "- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark)).unwrap_or(line);
    if line.starts_with("```") || line.chars().all(|letter| matches!(letter, '-' | '*' | '_' | '=')) {
        return String::new();
    }
    line.replace("**", "").replace("__", "").replace('`', "").trim().to_owned()
}

/// Whether an assistant stands on screen now. `working`: a turn of its runs; `open`: you have its chat
/// or its menu open, or are carrying it.
#[must_use]
pub fn stands(kept: &Kept, said: &Said, working: bool, open: bool) -> bool {
    match kept.when {
        When::Always => true,
        When::Never => open,
        When::HasSomething => open || said.holds() || (working && said.asked) || said.bubble(kept.put_away).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::thread::BriefSection;

    fn message(id: u64, from: From, text: &str, card: Option<Card>) -> Message {
        Message { id, at: 0, from, text: text.to_owned(), card, state: None, reply_to: None }
    }

    fn held(id: u64) -> Message {
        let card = Card::Draft { action: id, to: "Ana".into(), text: "Tomorrow works.".into() };
        message(id, From::Assistant, "", Some(card))
    }

    fn urgent(id: u64) -> Message {
        let card = Card::Urgent { source: "Chat".into(), title: "The site is down".into(), why: "Ana waits.".into() };
        message(id, From::Assistant, "Ana waits.", Some(card))
    }

    fn digest(id: u64) -> Message {
        let sections = vec![BriefSection { source: "Mail".into(), items: vec!["An invoice".into()] }];
        message(id, From::Assistant, "", Some(Card::Brief { sections, muted: 0 }))
    }

    const COMES: Kept = Kept { when: When::HasSomething, spot: None, put_away: 0 };

    #[test]
    fn it_comes_with_its_bubble_and_leaves_once_put_away() {
        let quiet_thread = said(&[digest(1)], 0, true, false);
        assert!(!stands(&COMES, &quiet_thread, false, false), "all read: nothing to come for");
        let news =
            said(&[digest(1), message(2, From::Assistant, "## Today\n\n- **Ana** moved `v2`", None)], 1, true, false);
        let bubble = news.bubble(0).expect("a bubble");
        assert_eq!((bubble.message, bubble.lines.as_slice()), (2, ["Ana moved v2".to_owned()].as_slice()));
        assert!(stands(&COMES, &news, false, false));
        let put_away = Kept { put_away: 2, ..COMES };
        assert_eq!(news.bubble(2), None);
        assert!(!stands(&put_away, &news, false, false), "put away, though still unread");
        assert!(stands(&put_away, &news, false, true), "its chat is open");
        assert!(stands(&Kept { when: When::Always, ..put_away.clone() }, &quiet_thread, false, false));
        let never = Kept { when: When::Never, ..COMES };
        assert!(!stands(&never, &said(&[held(1)], 1, true, false), true, false));
        assert!(stands(&never, &quiet_thread, false, true), "its notification opened its chat");
    }

    #[test]
    fn a_bubbles_words_wrap_to_three_lines_and_leave_one_for_what_comes_after() {
        for (needs, lines) in [
            (vec![1], vec![1]),
            (vec![5], vec![3]),
            (vec![1, 2], vec![1, 2]),
            (vec![1, 4], vec![1, 2]),
            (vec![4, 1], vec![2, 1]),
            (vec![1, 1], vec![1, 1]),
            (vec![1, 1, 1], vec![1, 1, 1]),
            (vec![2, 1, 2], vec![2, 1]),
            (vec![1, 1, 2], vec![1, 1, 1]),
        ] {
            assert_eq!(share(&needs), lines, "{needs:?}");
        }
    }

    #[test]
    fn what_waits_for_a_yes_keeps_it_there_until_answered() {
        let mut thread = vec![held(1), digest(2)];
        let waiting = said(&thread, 0, true, false);
        assert_eq!(
            waiting.bubble(0).map(|words| words.lines.clone()),
            Some(vec!["Send this reply to Ana?".into(), "Tomorrow works.".into()])
        );
        assert!(stands(&Kept { put_away: 2, ..COMES }, &waiting, false, false), "read and put away, still waiting");
        thread[0].state = Some(CardState::Later);
        assert!(said(&thread, 0, true, false).holds(), "put off isn't answered");
        for answered in [CardState::Sent, CardState::Dropped, CardState::Expired, CardState::Failed] {
            thread[0].state = Some(answered);
            let after = said(&thread, 0, true, false);
            assert!(!stands(&Kept { put_away: 2, ..COMES }, &after, false, false), "{answered:?}");
        }
    }

    #[test]
    fn it_stays_while_it_works_on_what_you_asked_but_not_on_its_own_work() {
        let mut thread = vec![digest(1), message(2, From::You, "What's open?", None)];
        assert!(stands(&COMES, &said(&thread, 0, true, false), true, false));
        // Something else it said meanwhile isn't the answer.
        thread.push(digest(3));
        assert!(stands(&COMES, &said(&thread, 0, true, false), true, false));
        thread.push(Message { reply_to: Some(2), ..message(4, From::Assistant, "Two issues.", None) });
        assert!(
            !stands(&COMES, &said(&thread, 0, true, false), true, false),
            "answered and read: that's a digest it writes"
        );
    }

    #[test]
    fn the_bubble_shows_what_matters_most_of_what_came_since() {
        let thread = [urgent(1), held(2), digest(3)];
        let shown = |put_away| said(&thread, 3, true, false).bubble(put_away).map(|words| words.message);
        assert_eq!(shown(0), Some(2), "a yes first");
        assert_eq!(shown(2), Some(3), "only what came since");
        assert_eq!(said(&[urgent(1), digest(2)], 2, true, false).bubble(0).map(|words| words.message), Some(1));
        let learned = Card::Learned { rule: "r1".into(), text: "Skip invoices".into(), memory: false };
        let thread = [digest(1), message(2, From::Assistant, "", Some(learned))];
        assert_eq!(said(&thread, 2, true, false).bubble(0).map(|words| words.message), Some(1));
    }

    #[test]
    fn a_reminder_shows_once_it_comes_also_in_quiet_hours_and_not_when_its_set() {
        let set = Card::Reminder { reminder: "t1".into(), text: "Reminder set: A poem, today at 16:00".into() };
        let mut thread = vec![
            message(1, From::You, "Message me at 16:00 with a poem.", None),
            message(2, From::Akyba, "Reminder set: A poem, today at 16:00", Some(set)),
        ];
        assert_eq!(said(&thread, 1, true, false).bubble(0), None, "the answer after it says so");
        thread.push(Message { reply_to: Some(1), ..message(3, From::Assistant, "I will.", None) });
        thread.push(Message {
            reply_to: Some(2),
            ..message(4, From::Assistant, "Roses\nare red,\nthe build\nis green.", None)
        });
        thread.push(digest(5));
        let quiet = said(&thread, 4, true, true);
        let came = quiet.bubble(0).expect("a bubble");
        assert_eq!((came.message, came.lines.concat()), (4, "Rosesare red,the build".to_owned()));
        assert!(came.kind.cannot_wait(), "also over a pane");
    }

    #[test]
    fn quiet_hours_and_a_pause_hold_back_what_they_hold_back_from_notifications() {
        let answer = Message { reply_to: Some(1), ..message(2, From::Assistant, "Done.", None) };
        // (message, in quiet hours, while paused)
        for (message, in_quiet, while_paused) in
            [(digest(2), false, false), (urgent(2), true, false), (held(2), true, true), (answer, true, true)]
        {
            let shows = |on, quiet| said(std::slice::from_ref(&message), 1, on, quiet).bubble(0).is_some();
            assert!(shows(true, false));
            assert_eq!((shows(true, true), shows(false, false)), (in_quiet, while_paused), "{message:?}");
        }
    }

    #[test]
    fn the_one_that_stood_there_stays_and_the_others_come_when_they_have_something() {
        let ids = ["asst-1".to_owned(), "asst-2".to_owned()];
        let mut kept = OnScreen::default();
        assert!(!kept.settle(Some("asst-2"), Some([40., 60.]), &[]), "not read yet");
        assert!(kept.settle(Some("asst-2"), Some([40., 60.]), &ids));
        assert_eq!(kept.of("asst-2"), Kept { when: When::Always, spot: Some([40., 60.]), put_away: 0 });
        assert_eq!(kept.of("asst-1").when, When::HasSomething);
        // Its choice since is kept, whatever the old settings still say.
        kept.change("asst-2", |kept| kept.when = When::Never);
        assert!(!kept.settle(Some("asst-2"), None, &ids));
        assert_eq!(kept.of("asst-2").when, When::Never);

        for gone in [None, Some("asst-9")] {
            let mut kept = OnScreen::default();
            kept.settle(gone, None, &ids);
            assert_eq!(kept.of("asst-1").when, When::Always, "the corner showed the first");
        }
        let read: OnScreen =
            serde_json::from_str(r#"{"settled":true,"assistants":{"asst-1":{"when":"never"}}}"#).expect("reads");
        assert_eq!(read.of("asst-1"), Kept { when: When::Never, ..Kept::default() });
    }
}
