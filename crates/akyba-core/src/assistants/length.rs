//! How long an assistant's messages are, beside how it talks ([`super::personality`]): as it writes
//! by itself, shorter, the shortest, or as the person says in their own words. It reaches everything the
//! assistant writes for the person, answers, what its jobs tell, digests and the weekly question, after
//! its character, so it wins on length. Never on facts: who, what's asked of the person, when, links and
//! drafts always stay, and so do the lines a telling starts and ends with.
//!
//! Kept beside the settings (`length.json`) are the choice and the person's text, never the built-in
//! words: those are Akyba's, so better ones reach every assistant.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::home::{read_json, write_json};

/// The longest text of the person's own.
pub const LONGEST: usize = 2000;

/// How long its messages are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// As it writes by itself: nothing added.
    #[default]
    Normal,
    Short,
    Shortest,
    /// As the person says, in their words.
    Own,
}

impl Level {
    /// In the order they're offered.
    pub const ALL: [Self; 4] = [Self::Normal, Self::Short, Self::Shortest, Self::Own];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Short => "Short",
            Self::Shortest => "Shortest",
            Self::Own => "My own",
        }
    }

    /// What it means, for the model; nothing for `Normal` and `Own`.
    fn means(self) -> &'static str {
        match self {
            Self::Normal | Self::Own => "",
            Self::Short => {
                "Write much shorter messages with nothing unnecessary: don't restate what the person said, give no context they already know, no pleasantries, and one or two sentences per item. Your character shows in a few words at most."
            }
            Self::Shortest => {
                "Get straight to the point and say only what's actionable: one line per item, such as \"Ana: are the launch notes ready? Draft below.\" No character line, and no explanations unless the person asks."
            }
        }
    }
}

/// What the person chose.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Length {
    /// One a newer Akyba has counts as the default.
    #[serde(default, deserialize_with = "level_or_default")]
    pub level: Level,
    /// The person's words on length and form. They stay when they go back to a level.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub own: String,
}

fn level_or_default<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Level, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// What stays whatever the length: the facts, and the set lines.
const FACTS: &str = "Never at the cost of facts: who, what is asked of the person, deadlines, links and drafts always stay, and so do the From:, Link:, Needs you: and Also: lines.";

impl Length {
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
            return Err(format!("How long it writes can be {LONGEST} characters at most."));
        }
        Ok(Self { level: self.level, own })
    }

    /// What it's told of length: none for `Normal`, or `Own` with no words.
    fn told(&self) -> Option<String> {
        match self.level {
            Level::Normal => None,
            Level::Own => {
                let own = self.own.trim();
                (!own.is_empty()).then(|| format!("Length and form, in the person's words: {own}"))
            }
            level => Some(level.means().to_owned()),
        }
    }

    /// Its part of the frame, after the character: a paragraph, or nothing.
    #[must_use]
    pub fn words(&self) -> String {
        self.told()
            .map(|told| format!("\n\nHow long you write, which holds over your character: {told} {FACTS}"))
            .unwrap_or_default()
    }

    /// Its line in what each turn's message ends with, or nothing.
    #[must_use]
    pub fn note(&self) -> String {
        self.told()
            .map(|told| format!("\n- Length, over everything above on style: {told} {FACTS}"))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(level: Level, own: &str) -> Length {
        Length { level, own: own.into() }
    }

    #[test]
    fn normal_adds_nothing_and_each_built_in_level_has_its_own_words() {
        assert_eq!(at(Level::Normal, "Haiku only.").words(), "");
        assert_eq!(at(Level::Normal, "").note(), "");
        let short = at(Level::Short, "Haiku only.");
        let shortest = at(Level::Shortest, "Haiku only.");
        assert!(short.words().contains("one or two sentences per item"), "{}", short.words());
        assert!(shortest.note().contains("one line per item"), "{}", shortest.note());
        for length in [&short, &shortest] {
            assert!(!length.words().contains("Haiku"), "the person's words wait");
            assert!(length.words().contains("deadlines, links and drafts"), "never at the cost of facts");
            assert!(length.note().contains("Needs you:"), "the set lines stay");
        }
    }

    #[test]
    fn my_own_replaces_the_built_in_words_and_says_nothing_without_words() {
        let own = at(Level::Own, " Bullet points, never more than five. ");
        assert!(own.words().contains("Bullet points, never more than five."));
        assert!(!own.words().contains("one or two sentences") && !own.words().contains("one line per item"));
        assert_eq!(at(Level::Own, " ").words(), "");
        assert_eq!(own.checked().expect("short enough").own, "Bullet points, never more than five.");
        assert!(at(Level::Own, &"x".repeat(LONGEST + 1)).checked().is_err());
    }

    #[test]
    fn a_choice_from_a_newer_akyba_reads_as_normal_and_the_words_wait() {
        let read: Length = serde_json::from_str(r#"{"level":"tiny","own":"Mine."}"#).expect("reads");
        assert_eq!(read, at(Level::Normal, "Mine."));
        let none: Length = serde_json::from_str("{}").expect("reads");
        assert_eq!(none, Length::default());
    }
}
