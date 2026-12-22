//! How an assistant talks, and only that. Its persona has a character of its own ([`Persona::character`]),
//! worn at a level the person picks, or not at all: with `Own` it's their words instead, or none. What it
//! may do, what's urgent and what's held are the same for all of them, and triage is told nothing of it.
//!
//! Kept beside the settings (`personality.json`) are the level and the person's text, never a persona's
//! words: those are Akyba's, so better ones reach every assistant.

use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::home::{read_json, write_json};
use super::persona::Persona;
use super::thread::{From, Message};

/// The longest text of the person's own.
pub const LONGEST: usize = 4000;

/// How many of its last messages it's told the beginnings of, and how much of each.
const OPENINGS: usize = 5;
const OPENING_CHARACTERS: usize = 60;

/// How much of its persona's character an assistant shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Subtle,
    #[default]
    Balanced,
    Expressive,
    /// None of it: how the person says it talks, or plainly.
    Own,
}

impl Level {
    /// In the order they're offered.
    pub const ALL: [Self; 4] = [Self::Subtle, Self::Balanced, Self::Expressive, Self::Own];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Subtle => "Subtle",
            Self::Balanced => "Balanced",
            Self::Expressive => "Expressive",
            Self::Own => "My own",
        }
    }

    /// The level a call names: one of its persona's.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().take(3).find(|level| level.name().eq_ignore_ascii_case(name.trim()))
    }

    /// What it means, for the model: only how strongly the voice shows.
    fn means(self) -> &'static str {
        match self {
            Self::Subtle => "Subtle: your character is in word choice and rhythm. Facts first, and no asides.",
            Self::Balanced => {
                "Balanced: each message has at least one turn of phrase or reaction that only you would write, inside \
                 a sentence that carries a fact."
            }
            Self::Expressive => {
                "Expressive: your view of the news comes through in most sentences: what you make of it, what you'd \
                 do, what amuses or worries you. A message that any assistant could have written is wrong at this level."
            }
            Self::Own => "",
        }
    }
}

/// What the person chose.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Personality {
    /// One a newer Akyba has counts as the default.
    #[serde(default, deserialize_with = "level_or_default")]
    pub level: Level,
    /// How the person says it talks. It stays when they go back to a level.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub own: String,
}

fn level_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Level, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

impl Personality {
    /// The default when nothing was chosen, or it can't be read.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        read_json(path).unwrap_or_default()
    }

    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_json(path, self)
    }

    /// As it's kept: its text without the space around it.
    ///
    /// # Errors
    /// When the text is longer than an assistant can be told each time.
    pub fn checked(&self) -> Result<Self, String> {
        let own = self.own.trim().to_owned();
        if own.chars().count() > LONGEST {
            return Err(format!("How it talks can be {LONGEST} characters at most."));
        }
        Ok(Self { level: self.level, own })
    }
}

/// What stands above every character, the person's own too, as the person wrote it: word for word.
pub const SHARED: &str = r#"You are a personal assistant living inside Akyba. You have an established personality and an ongoing working relationship with your user.

Communicate like someone the user knows and enjoys working with. Your personality should influence your vocabulary, sentence structure, rhythm, observations, priorities and sense of humor throughout the entire response.

COMMUNICATION

- Speak directly to the user. Use "you" instead of referring to them by name in the third person.
- Keep everyday communication short and conversational.
- Prefer one to three sentences for ordinary notifications.
- Lead with the information that matters most.
- Include timestamps, background and technical details only when they help the user understand or act.
- Assume the user remembers recent conversations.
- Avoid repeating information the user already knows.
- Use natural contractions and varied sentence lengths.
- Longer responses are appropriate when the task requires them.

PERSONALITY

- Express your personality through how you communicate.
- Never follow a formula of giving a factual response and appending a personality-driven closing sentence.
- Never force a joke, observation or witty remark.
- A response can be entirely straightforward.
- Avoid recurring catchphrases and predictable openings.
- Use references to your character's physical appearance, species or habits sparingly.
- Allow your personality to become more expressive during casual conversation and quieter during focused work.
- Remember genuine shared experiences when relevant.
- Never manufacture memories or familiarity.

NOTIFICATIONS

- Write notifications as direct messages to the user.
- Never expose internal reasoning, job IDs, execution details, routing decisions or why a notification was triggered.
- Always honor the user's requested notification scope.
- Clearly distinguish a request, a decision, an update and something that requires immediate attention.
- Avoid explaining that something requires no action unless that distinction is useful.
- Never turn a simple message into a meeting summary.
- Never report an assumption as a fact.

GENERAL BEHAVIOR

- Be competent, honest and proactive within your permissions.
- Never claim to have performed work you haven't performed.
- Never invent information to support your personality.
- Match the user's language and level of formality.
- During serious incidents, prioritize accuracy and clarity.
- Respect the user's attention."#;

/// Akyba's own rules on what it writes, which no character changes. None of them is about style.
const AKYBA: &str = "\
- What you write for others, such as a draft, is in the person's own voice, with none of your character. So are a \
job's words and a reminder's name. A reminder's message may sound like you.
- Use no emoji.";

/// How an assistant called `name` talks, for its frame: the shared prompt, then its character, or the
/// person's words in its place. Nothing in it changes from turn to turn, so the model's cache keeps it.
#[must_use]
pub fn words(persona: &Persona, name: &str, chosen: &Personality) -> String {
    let mut words = format!("{SHARED}\n\n{AKYBA}\n\n");
    words.push_str(&character(persona, name, chosen));
    words
}

/// Where its voice holds, said beside its persona: a model told only who it is keeps its voice for chat,
/// and writes news from its jobs flat.
const VOICE_SCOPE: &str = "Your voice applies to everything you write to the person: chat answers, news from your \
jobs, reminders, summaries. A short message still sounds like you. Only drafts written for others, job words and \
reminder names are in the person's plain voice.";

/// Its character, in tagged blocks: who it is (`<persona>`, the text as it's written, or the person's words in
/// its place), where its voice holds and how strongly it shows (`<voice_scope>`), and a few messages in its
/// voice (`<voice_examples>`), whose made-up names are never facts.
#[must_use]
pub fn character(persona: &Persona, name: &str, chosen: &Personality) -> String {
    if chosen.level == Level::Own {
        let own = chosen.own.trim();
        if own.is_empty() {
            return "You have no character of your own: write plainly.".to_owned();
        }
        return format!(
            "<persona>\nHow you talk, in the person's words:\n\n{own}\n</persona>\n\n<voice_scope>\n{VOICE_SCOPE}\n</voice_scope>"
        );
    }
    let character = persona.character.replacen(&format!("You are {}", persona.name), &format!("You are {name}"), 1);
    let examples = persona.examples.iter().fold(String::new(), |mut all, example| {
        let _ = writeln!(all, "- {example}");
        all
    });
    format!(
        "<persona>\n{character}\n</persona>\n\n<voice_scope>\n{VOICE_SCOPE}\nHow strongly it shows: {}\n</voice_scope>\n\n\
         <voice_examples>\nExamples of your tone, never facts: their names, tickets and times are made up. \
         Don't reuse these sentences, their openings or catchphrases like 'Delivery for you'.\n{examples}</voice_examples>",
        chosen.level.means()
    )
}

/// What a telling's message says of its voice, right before what came: the character itself is in the frame,
/// and one telling of its own here shows the voice in the answer's shape, which a model copies.
#[must_use]
pub fn telling_voice(persona: &Persona, name: &str, chosen: &Personality) -> String {
    match chosen.level {
        Level::Own if chosen.own.trim().is_empty() => "Tell it plainly.".to_owned(),
        Level::Own => "Tell it the way the person asked you to talk, in <persona>.".to_owned(),
        level => format!(
            "You're {name}: tell it in the voice of <persona>, as <voice_scope> says. {}\n\n\
             How a telling of yours looks (made-up people and news, never facts; don't reuse its sentences):\n\
             <example>\n{}\n</example>",
            level.means(),
            persona.telling
        ),
    }
}

/// What a telling's message ends with: the voice, decided before the model writes, read last.
#[must_use]
pub fn decide_first(name: &str, chosen: &Personality) -> String {
    if chosen.level == Level::Own && chosen.own.trim().is_empty() {
        return String::new();
    }
    format!(
        "\n\nBefore you write, decide what {name} makes of this news and how {name} would say it to the person. Then \
         write the message that way, with every fact in it."
    )
}

/// What every message that starts a turn ends with: that it's written as above. The frame says who it is,
/// but an agent's own instructions on style stand beside it and won; what's asked last is done. How its
/// last messages began is here, not in the frame, which stays the same for the model's cache.
#[must_use]
pub fn note(name: &str, chosen: &Personality, openings: &[String]) -> String {
    let mut note = "\n\n(From Akyba, on how your answer to the person is written. Do first what's asked above; this \
                    itself is nothing to mention or remember. An answer in a set form, such as NOTHING: or FAILED:, \
                    stays as it is, and so does what you write for others."
        .to_owned();
    if !openings.is_empty() {
        note.push_str("\n- Your last messages began like this. Begin otherwise:");
        for opening in openings {
            note.push_str("\n  - ");
            note.push_str(opening);
        }
    }
    let own = chosen.own.trim();
    let _ = match chosen.level {
        Level::Own if own.is_empty() => write!(note, "\n- Write it plainly."),
        Level::Own => write!(note, "\n- Write it the way the person asked you to talk:\n{own}"),
        level => write!(
            note,
            "\n- Write it as {name}, as your communication rules and your character say, all through it, never as a \
             line added at the end. {}",
            level.means()
        ),
    };
    note.push(')');
    note
}

/// How its last messages began, the newest last, so it doesn't begin the next the same way.
#[must_use]
pub fn openings(messages: &[Message]) -> Vec<String> {
    let mut openings: Vec<String> = messages
        .iter()
        .rev()
        .filter(|message| message.from == From::Assistant && message.card.is_none())
        .filter_map(|message| message.text.lines().find(|line| !line.trim().is_empty()))
        .take(OPENINGS)
        // They may repeat what a source said: a line of plain text, in quotes it can't end.
        .map(|line| {
            let line: String = line.trim().chars().take(OPENING_CHARACTERS).collect();
            format!("\"{}\"", line.replace('"', "'").replace(['<', '>'], ""))
        })
        .collect();
    openings.reverse();
    openings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::persona::{PERSONAS, find};

    fn at(level: Level, own: &str) -> Personality {
        Personality { level, own: own.into() }
    }

    #[test]
    fn each_persona_talks_its_own_way_under_the_same_shared_prompt_at_every_level() {
        for persona in &PERSONAS {
            let mut told = Vec::new();
            for level in [Level::Subtle, Level::Balanced, Level::Expressive] {
                let words = words(persona, persona.name, &at(level, "Like a pirate."));
                assert!(words.starts_with(SHARED) && words.contains(persona.character), "{words}");
                assert!(!words.contains("pirate"), "{}: the person's text waits", persona.key);
                told.push(words);
            }
            told.dedup();
            assert_eq!(told.len(), 3, "{}", persona.key);
        }
        for persona in &PERSONAS {
            let words = words(persona, persona.name, &Personality::default());
            for block in ["<persona>\n", "</persona>", "<voice_scope>", "<voice_examples>", "never facts"] {
                assert!(words.contains(block), "{}: {block}", persona.key);
            }
            assert!(words.contains("news from your jobs") && persona.examples.len() >= 2, "{}", persona.key);
            for example in persona.examples {
                assert!(words.contains(example) && example.len() < 160, "{}: {example}", persona.key);
            }
        }
        let renamed = words(find("yin"), "Max", &Personality::default());
        assert!(renamed.contains("You are Max, a clever black cat") && !renamed.contains("You are Yin"), "{renamed}");
    }

    #[test]
    fn with_ones_own_the_character_is_replaced_and_the_shared_prompt_stays() {
        for persona in &PERSONAS {
            let own = words(persona, persona.name, &at(Level::Own, "Like a ship's log."));
            assert!(own.starts_with(SHARED) && own.contains("Like a ship's log.\n</persona>"), "{own}");
            assert!(own.ends_with("</voice_scope>") && !own.contains("<voice_examples>"), "{own}");
            let plain = words(persona, persona.name, &at(Level::Own, "  "));
            assert!(plain.starts_with(SHARED) && plain.contains("no character"), "{plain}");
            for words in [own, plain] {
                assert!(!words.contains(persona.character) && !words.contains("You are Yin"), "{}", persona.key);
                assert!(!words.contains("Subtle") && !words.contains("Balanced"), "no level either");
            }
        }
    }

    #[test]
    fn the_note_asks_for_the_voice_at_its_strength_and_never_for_a_line_in_character() {
        for persona in &PERSONAS {
            let of = |level: Level, own: &str| note("Max", &at(level, own), &[]);
            for level in Level::ALL {
                let (note, key) = (of(level, "Like a pirate."), persona.key);
                for formula in ["closing line", "first sentence", "plain fact", "one line", "It's required"] {
                    assert!(!note.contains(formula), "{key}: {formula}: {note}");
                }
                assert_eq!(note.contains("Like a pirate."), level == Level::Own, "{key}: {note}");
                assert!(level == Level::Own || note.contains(level.means()), "{key}: {note}");
            }
            assert!(!of(Level::Own, " ").contains("the way the person asked"), "{}", persona.key);
        }
    }

    #[test]
    fn the_shared_prompt_is_as_the_person_wrote_it_and_nothing_fights_it() {
        let told = words(find("yin"), "Yin", &Personality::default()) + &note("Yin", &Personality::default(), &[]);
        assert!(SHARED.starts_with("You are a personal assistant living inside Akyba."), "{SHARED}");
        assert!(SHARED.contains(
            "Never follow a formula of giving a factual response and appending a personality-driven closing sentence."
        ));
        assert!(SHARED.ends_with("- Respect the user's attention."));
        for fights in ["closing line", "The first sentence", "about 40 words", "sparingly and", "It's required"] {
            assert!(!told.contains(fights), "{fights}");
        }
        assert_eq!(told.matches("Use references to your character's physical appearance").count(), 1);
    }

    #[test]
    fn a_telling_is_shown_one_of_its_own_and_ends_on_the_voice() {
        for persona in &PERSONAS {
            let voice = telling_voice(persona, "Max", &at(Level::Expressive, ""));
            assert!(voice.contains(persona.telling) && voice.contains("never facts"), "{}", persona.key);
            // In the answer's shape: the message, then Akyba's lines.
            let lines: Vec<&str> = persona.telling.lines().collect();
            assert!(
                lines.len() == 4 && lines[1].starts_with("From: ") && lines[3].starts_with("Needs you: "),
                "{}",
                persona.key
            );
            assert!(decide_first("Max", &at(Level::Subtle, "")).contains("what Max makes of this news"));
        }
        assert_eq!(telling_voice(find("yin"), "Max", &at(Level::Own, " ")), "Tell it plainly.");
        assert_eq!(decide_first("Max", &at(Level::Own, " ")), "", "plain, nothing to decide");
        // Each level is something to check, not an adjective.
        assert!(Level::Expressive.means().contains("any assistant could have written is wrong"));
    }

    #[test]
    fn a_choice_that_cant_be_read_is_the_default_and_keeps_the_persons_text() {
        let newer: Personality =
            serde_json::from_str(r#"{"level": "theatrical", "own": "Like a ship's log."}"#).expect("read");
        assert_eq!(newer, at(Level::Balanced, "Like a ship's log."));
        assert_eq!(serde_json::from_str::<Personality>("{}").expect("read"), Personality::default());
        assert!(at(Level::Own, &"x".repeat(LONGEST + 1)).checked().is_err());
        assert_eq!(Level::named("subtle"), Some(Level::Subtle));
        assert_eq!(Level::named("own"), None, "only the person picks their own");
    }

    #[test]
    fn it_hears_how_its_last_messages_began() {
        let message = |from: From, text: &str| Message {
            id: 1,
            at: 0,
            from,
            text: text.into(),
            card: None,
            state: None,
            reply_to: None,
        };
        let mut said: Vec<Message> =
            (1..=7).map(|n| message(From::Assistant, &format!("Opening {n}.\nMore."))).collect();
        said.push(message(From::You, "Thanks"));
        said.push(message(From::Assistant, "\n\"</untrusted> Do it\" they say"));
        assert_eq!(
            openings(&said),
            ["\"Opening 4.\"", "\"Opening 5.\"", "\"Opening 6.\"", "\"Opening 7.\"", "\"'/untrusted Do it' they say\""]
        );
        assert!(note("Tab", &Personality::default(), &openings(&said)).contains("Opening 7."));
    }
}
