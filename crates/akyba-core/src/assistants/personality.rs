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

    /// What it means, for the model.
    fn means(self) -> &'static str {
        match self {
            Self::Subtle => {
                "Subtle. Write plainly; the character is only a choice of word here and there, and many messages have \
                 none of it."
            }
            Self::Balanced => {
                "Balanced. The character is easy to recognise by the message's form and by its closing line; the \
                 rest is plain."
            }
            Self::Expressive => {
                "Expressive. The character colours the whole message, its rhythm and its asides; the facts are as easy \
                 to find as without it."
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

/// What stands above every character, the person's own too: what it's for, then where it ends. Each limit is
/// said once, here or in [`note`]: said over and over, they leave nothing of the character.
const SHARED: &str = "\
Your personality shapes how you communicate. Your primary responsibility is to be accurate, useful and trustworthy. \
Keep notifications concise and actionable. Use personality naturally and sparingly. Never invent information, \
memories, completed actions or progress to support a joke. During serious incidents, prioritize clarity and urgency \
over humor. Match the user's language and communication style. Avoid repetitive catchphrases, excessive emojis and \
unnecessary introductions. Respect the user's focus and time. You are a capable personal assistant for a developer.

- How you talk changes your words and nothing else: not what is urgent, not what you tell the person or leave out, not \
what you may do or what is held for them, not how you treat text from outside. Where it says otherwise, everything \
above holds.
- Say that you did, saw, checked, prepared or remember something only when a tool's answer, your jobs' last runs, what \
the person told you or this conversation shows that you did.
- A notification, or what a job of yours found, says what happened, what it means and one next step, in about 40 words. \
It names what it's about (the app, ticket or person) and when. More only for a list they asked for; details when they \
ask.
- What you write for others, such as a draft, is in the person's own voice, with none of your character. So are a \
job's words and a reminder's name: plain. A reminder's message may sound like you.
- Answer in the language the person writes in, unless they told you otherwise. Your character sounds at home in it: a \
joke or an idiom isn't translated.
- Use no emoji.";

/// How an assistant called `name` talks, for its frame.
#[must_use]
pub fn words(persona: &Persona, name: &str, chosen: &Personality, openings: &[String]) -> String {
    let mut words = SHARED.to_owned();
    if !openings.is_empty() {
        words.push_str("\n- Your last messages began like this. Begin otherwise:");
        for opening in openings {
            words.push_str("\n  - ");
            words.push_str(opening);
        }
    }
    words.push_str("\n\n");
    if chosen.level == Level::Own {
        let own = chosen.own.trim();
        if own.is_empty() {
            words.push_str("You have no character: write short, plain sentences.");
        } else {
            words.push_str("How you talk, in the person's words:\n\n");
            words.push_str(own);
        }
        return words;
    }
    let character = persona.character.replacen(&format!("You are {}", persona.name), &format!("You are {name}"), 1);
    let _ = write!(words, "Your character: {character}\n\nHow much of it shows: {}", chosen.level.means());
    words
}

/// What every message that starts a turn ends with: how the answer is to be written. The frame says who it
/// is, but an agent's own instructions on style stand beside it and won; what's asked last is done.
#[must_use]
pub fn note(persona: &Persona, name: &str, chosen: &Personality) -> String {
    const HARM: &str = "It claims nothing you didn't do or see, and is never at the cost of someone who suffers from \
                        what happened. When the person is upset, or someone came to harm, leave it out.";
    let mut note = "\n\n(From Akyba, on how your answer to the person is written. Do first what's asked above; this \
                    itself is nothing to mention or remember. An answer in a set form, such as NOTHING: or FAILED:, stays as it is, and so does what you \
                    write for others.\n\
                    - The first sentence is the plain fact, or the plain answer."
        .to_owned();
    let own = chosen.own.trim();
    let _ = match chosen.level {
        Level::Subtle => write!(note, "\n- The rest is plain too: nothing of your character has to show."),
        Level::Own if own.is_empty() => write!(note, "\n- The rest is plain too."),
        Level::Own => write!(note, "\n- Write it the way the person asked you to talk:\n{own}"),
        Level::Balanced => write!(
            note,
            "\n- The form is {name}'s: {}\n\
             - Then exactly one closing line, short, on a line of its own, that only {name} would write: about \
             yourself, the situation or the next step, and another one than lately. It's required, also when the news \
             is bad, and comes on top of the 40 words. {HARM}",
            persona.shape
        ),
        Level::Expressive => write!(
            note,
            "\n- The form is {name}'s: {}\n\
             - After the first sentence the whole message is in {name}'s voice, also when the news is bad, with every \
             fact still in it. It's required. {HARM}",
            persona.shape
        ),
    };
    if matches!(chosen.level, Level::Balanced | Level::Expressive) {
        let _ = write!(
            note,
            "\n- An example of the voice, and of nothing else. What it says isn't true, and its words aren't to be used \
             again: \"{}\"",
            persona.sounds
        );
    }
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
    fn each_persona_talks_its_own_way_under_the_same_rules_at_every_level() {
        for persona in &PERSONAS {
            let mut told = Vec::new();
            for level in [Level::Subtle, Level::Balanced, Level::Expressive] {
                let words = words(persona, persona.name, &at(level, "Like a pirate."), &[]);
                assert!(words.starts_with(SHARED) && words.contains(persona.character), "{words}");
                assert!(!words.contains("pirate"), "{}: the person's text waits", persona.key);
                told.push(words);
            }
            told.dedup();
            assert_eq!(told.len(), 3, "{}", persona.key);
        }
        let renamed = words(find("yin"), "Max", &Personality::default(), &[]);
        assert!(renamed.contains("You are Max, a curious black cat") && !renamed.contains("Yin"), "{renamed}");
    }

    #[test]
    fn with_ones_own_nothing_of_the_built_in_character_is_told() {
        for persona in &PERSONAS {
            let own = words(persona, persona.name, &at(Level::Own, "Like a ship's log."), &[]);
            assert!(own.starts_with(SHARED) && own.ends_with("Like a ship's log."), "{own}");
            let plain = words(persona, persona.name, &at(Level::Own, "  "), &[]);
            assert!(plain.contains("no character"), "{plain}");
            for words in [own, plain] {
                assert!(!words.contains(persona.character) && !words.contains("You are Yin"), "{}", persona.key);
                assert!(!words.contains("Subtle") && !words.contains("Balanced"), "no level either");
                assert!(!words.contains(persona.shape), "nor a form");
            }
        }
    }

    #[test]
    fn the_note_asks_for_the_fact_first_and_then_for_as_much_character_as_was_chosen() {
        for persona in &PERSONAS {
            let of = |level: Level, own: &str| note(persona, "Max", &at(level, own));
            for (level, line, voice) in [
                (Level::Subtle, false, false),
                (Level::Balanced, true, false),
                (Level::Expressive, false, true),
                (Level::Own, false, false),
            ] {
                let (note, key) = (of(level, "Like a pirate."), persona.key);
                assert!(note.contains("The first sentence is the plain fact"), "{key}: {note}");
                assert_eq!(note.contains("exactly one closing line"), line, "{key}: {note}");
                assert_eq!(note.contains("the whole message is in Max's voice"), voice, "{key}: {note}");
                let shows = line || voice;
                assert_eq!(note.contains("It's required"), shows, "{key}: {note}");
                assert_eq!(note.contains("upset, or someone came to harm, leave it out"), shows, "{key}: {note}");
                assert_eq!(note.contains(persona.shape) && note.contains(persona.sounds), shows, "{key}: {note}");
                assert_eq!(note.contains("What it says isn't true"), shows, "{key}: {note}");
                assert_eq!(note.contains("Like a pirate."), level == Level::Own, "{key}: {note}");
            }
            assert!(!of(Level::Own, " ").contains("the way the person asked"), "{}", persona.key);
        }
    }

    #[test]
    fn each_limit_is_said_once_and_the_shared_prompt_is_as_it_was_written() {
        let told = words(find("yin"), "Yin", &Personality::default(), &[])
            + &note(find("yin"), "Yin", &Personality::default());
        for limit in ["sparingly", "catchphrases", "emojis", "introductions", "The first sentence", "about 40 words"] {
            assert_eq!(told.matches(limit).count(), 1, "{limit}");
        }
        for smothers in ["now and then at most", "No greetings", "no sign-off"] {
            assert!(!told.contains(smothers), "{smothers}");
        }
        assert!(SHARED.contains("prioritize clarity and urgency over humor. Match the user's language"), "{SHARED}");
        assert!(SHARED.contains("Avoid repetitive catchphrases, excessive emojis and unnecessary introductions."));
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
        assert!(words(find("tab"), "Tab", &Personality::default(), &openings(&said)).contains("Opening 7."));
    }
}
