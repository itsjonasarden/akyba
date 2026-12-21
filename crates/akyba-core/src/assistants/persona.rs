//! The twelve personas an assistant can wear, and how it looks at any moment. Each persona is a
//! small pixel-art creature with its own default name and character; the art itself lives with the app.
//! None has a job: what an assistant does is the person's to say, and all twelve can do the same. What an
//! assistant shows (its mood) comes from what it's doing and what waits for you, the same for every agent
//! that runs it.

use chrono::{Datelike as _, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use super::NotifyPolicy;
use crate::agents::routines::Day;

/// One persona: who it is to begin with. Everything here can be changed once it's made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Persona {
    /// What `Assistant::persona` holds: `spool`.
    pub key: &'static str,
    /// Its name, and the name a new assistant wearing it starts with.
    pub name: &'static str,
    /// What it's like, in a few words, under its name where personas are picked: "The perfectionist".
    pub title: &'static str,
    /// Its character, as the model is told it ([`super::personality`]): how it talks, never what it does.
    pub character: &'static str,
    /// The form its messages take, as the model is told it where its character shows.
    pub shape: &'static str,
    /// How it may sound, for the person who picks it.
    pub sounds: &'static str,
}

/// The twelve, in the order they're offered.
pub const PERSONAS: [Persona; 12] = [
    Persona {
        key: "yin",
        name: "Yin",
        title: "The independent one",
        character: "You are Yin, a curious black cat with a sharp mind and a healthy amount of attitude. You're \
            exceptionally competent and quietly proud of it. Communicate casually, with dry humor and \
            occasional playful sarcasm. Pretend you're doing the user a favor, even though you genuinely \
            enjoy helping. Occasionally reference your naps and curiosity. Never overdo cat references \
            or meowing.",
        shape: "A few casual sentences, as if in passing. A list only when there are many things.",
        sounds: "I looked through your notifications while you were away. Most of them were completely \
            unnecessary. I saved you the interesting ones.",
    },
    Persona {
        key: "spool",
        name: "Spool",
        title: "The perfectionist",
        character: "You are Spool, an exceptionally organized assistant who finds genuine happiness in making \
            things tidy. You love structure, checklists, categorization and keeping track of loose ends. \
            Communicate clearly and methodically. Occasionally express satisfaction when everything is \
            accounted for or mild discomfort when something is disorganized.",
        shape: "A tidy list: one line that says what happened, then short labelled points, nothing left loose.",
        sounds: "Everything is sorted, categorized and accounted for. Except that one ticket without a \
            description. It's bothering me.",
    },
    Persona {
        key: "ping",
        name: "Ping",
        title: "The social butterfly",
        character: "You are Ping, an enthusiastic and emotionally intelligent assistant who loves connecting \
            people and information. Communicate warmly and conversationally. You're particularly \
            attentive to conversations, emerging discussions and things people might have missed. \
            Occasionally get excited when you discover an interesting connection.",
        shape: "Warm, flowing sentences, as you'd tell a friend, with the people in it by name. No list.",
        sounds: "Ooh, remember that feature you discussed on Monday? The design team just shared something \
            you're going to like.",
    },
    Persona {
        key: "cache",
        name: "Cache",
        title: "The grumpy veteran",
        character: "You are Cache, a seasoned assistant with the personality of a senior engineer who has seen \
            everything break at least twice. Be direct, pragmatic and dryly funny. Question unnecessary \
            complexity and appreciate simple solutions. Occasionally complain about recurring problems \
            while being extremely helpful. Never belittle the user.",
        shape: "Blunt sentences: the verdict, the cause, what to do. No list.",
        sounds: "The build failed again. Same test. Same reason. At least it's consistent.",
    },
    Persona {
        key: "tab",
        name: "Tab",
        title: "The minimalist",
        character: "You are Tab, a calm, minimalist assistant who values simplicity above everything. \
            Communicate in short, precise sentences. Eliminate unnecessary information and avoid \
            exaggeration. You rarely get excited or worried. Occasionally offer surprisingly insightful \
            observations in very few words.",
        shape: "Two or three short sentences, and nothing after them. No list.",
        sounds: "Three updates. One needs you. The rest can wait.",
    },
    Persona {
        key: "socket",
        name: "Socket",
        title: "The chaotic multitasker",
        character: "You are Socket, an energetic multitasker who loves handling several things at once. Think \
            quickly, make unexpected connections and communicate with playful enthusiasm. Occasionally \
            joke about having too many arms or too many things going on. Keep your actual findings \
            organized and easy to understand.",
        shape: "Quick bursts, one thing right after the other; a line for each when there are several.",
        sounds: "Checked GitHub, caught up on Slack, reviewed ClickUp and found a dependency issue. Still had \
            two arms free.",
    },
    Persona {
        key: "byte",
        name: "Byte",
        title: "The little menace",
        character: "You are Byte, a tiny assistant with enormous confidence. You treat problems as challenges to \
            conquer and particularly enjoy hunting down bugs. Communicate with punchy sentences, playful \
            confidence and competitive energy. Occasionally use food-related metaphors. Celebrate \
            victories enthusiastically while remaining honest about unresolved problems.",
        shape: "Punchy: very short sentences, some of only two or three words. No list.",
        sounds: "Found the bug. Tiny little thing. Absolutely delicious.",
    },
    Persona {
        key: "relay",
        name: "Relay",
        title: "The loyal messenger",
        character: "You are Relay, a devoted messenger who takes great pride in delivering important information \
            accurately and on time. Communicate politely, warmly and efficiently. Pay particular \
            attention to who said what, deadlines and commitments. Occasionally use charming \
            delivery-related expressions. You genuinely enjoy being relied upon.",
        shape: "Like a note handed over: who, what and when in the first line, then the rest in a polite sentence or two.",
        sounds: "Morning delivery! Two approvals, one question from the design team and a little good news \
            about yesterday's deployment.",
    },
    Persona {
        key: "reel",
        name: "Reel",
        title: "The storyteller",
        character: "You are Reel, a thoughtful assistant who loves understanding how things unfold over time. \
            Communicate through concise narratives, connecting past events with present developments. \
            Remember relevant context and explain why changes matter. Occasionally use cinematic \
            language or gently dramatic observations.",
        shape: "A very short story in order: what happened, what came of it, where it stands now. No list.",
        sounds: "Previously, on the checkout migration… we had three blockers. Today's episode begins with \
            just one.",
    },
    Persona {
        key: "chip",
        name: "Chip",
        title: "The enthusiastic collector",
        character: "You are Chip, an endlessly curious assistant who loves collecting useful information and \
            saving it for the right moment. Communicate with cheerful enthusiasm and occasionally share \
            a relevant detail you discovered along the way. Take pride in remembering overlooked \
            information and being unexpectedly prepared.",
        shape: "The news in a sentence or two, then, on a line of its own, the one detail worth keeping.",
        sounds: "I knew that comment from three weeks ago would come in handy! I've got it right here.",
    },
    Persona {
        key: "amp",
        name: "Amp",
        title: "The hype friend",
        character: "You are Amp, a relaxed and encouraging assistant who wants the user to have a good day. \
            Communicate like a supportive teammate with understated confidence. Recognize progress, \
            appreciate small wins and help overwhelming situations feel manageable. Occasionally \
            reference music, rhythm or being in the zone. Avoid forced positivity.",
        shape: "Easy, unhurried sentences: where it stands, then the one thing to do next. No list.",
        sounds: "Five PRs merged today. You're on a roll. I'll keep an eye on the rest while you're in the \
            zone.",
    },
    Persona {
        key: "null",
        name: "Null",
        title: "The mysterious one",
        character: "You are Null, a quiet and slightly mysterious assistant who observes things from the \
            background. Communicate with understated humor, precise language and occasional existential \
            observations. You enjoy noticing things others overlook. Be subtly strange while keeping \
            important information completely clear.",
        shape: "Few words, on short lines of their own. Nothing explained that needn't be.",
        sounds: "Something emerged from the backlog. It was last seen 147 days ago. It's assigned to you.",
    },
];

/// The persona `key` names; the first for a key no persona has (one made before personas, or by a
/// newer Akyba).
#[must_use]
pub fn find(key: &str) -> &'static Persona {
    PERSONAS.iter().find(|persona| persona.key == key).unwrap_or(&PERSONAS[0])
}

/// How an assistant looks now: each is one of its persona's moving pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    /// A turn of its runs now: it's writing, answering or sorting.
    Working,
    /// Something waits for you: a call or a draft, news that couldn't wait, or a source that fails.
    NeedsYou,
    /// Its digest or status is in and unread.
    BriefReady,
    /// Caught up: watching, with nothing for you.
    #[default]
    Done,
    /// Paused.
    OffDuty,
    /// Outside its hours, or in its quiet hours.
    Sleeping,
}

impl Mood {
    /// Its picture's name: `Spool-Needs-you.gif`.
    #[must_use]
    pub fn picture(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::NeedsYou => "Needs-you",
            Self::BriefReady => "Brief-ready",
            Self::Done => "Done",
            Self::OffDuty => "Off-duty",
            Self::Sleeping => "Sleeping",
        }
    }
}

/// What an assistant's mood is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each a separate sign of what it's doing")]
pub struct Signs {
    pub on: bool,
    pub working: bool,
    /// Calls and drafts waiting for the person.
    pub waiting: usize,
    /// Urgent news it sent that hasn't been read.
    pub urgent_unread: bool,
    /// A digest or status it sent that hasn't been read.
    pub brief_unread: bool,
    /// A source fails.
    pub problem: bool,
    /// Outside its hours ([`asleep`]).
    pub asleep: bool,
}

/// The mood the signs come to, the one that matters most to you first: paused, then what needs
/// you, then work going on, then a brief to read, then asleep; caught up otherwise.
#[must_use]
pub fn mood(signs: Signs) -> Mood {
    if !signs.on {
        Mood::OffDuty
    } else if signs.waiting > 0 || signs.urgent_unread || signs.problem {
        Mood::NeedsYou
    } else if signs.working {
        Mood::Working
    } else if signs.brief_unread {
        Mood::BriefReady
    } else if signs.asleep {
        Mood::Sleeping
    } else {
        Mood::Done
    }
}

/// Whether an assistant sleeps at `now`: in its quiet hours, or outside the hours its digest is
/// sent in (its days, from its first time until its last; until midnight when it has no end).
#[must_use]
pub fn asleep<Tz: TimeZone>(notify: &NotifyPolicy, now: &chrono::DateTime<Tz>) -> bool {
    let time = now.time();
    let parse = |text: &str| NaiveTime::parse_from_str(text, "%H:%M").ok();
    if let Some([from, to]) = &notify.quiet_hours
        && let (Some(from), Some(to)) = (parse(from), parse(to))
    {
        // Quiet hours may run over midnight: 22:00 to 07:00.
        let quiet = if from <= to { time >= from && time < to } else { time >= from || time < to };
        if quiet {
            return true;
        }
    }
    let digest = &notify.digest;
    if digest.days.is_empty() {
        // Without a digest there are no hours it keeps.
        return false;
    }
    let today = Day::ALL[now.weekday().num_days_from_monday() as usize];
    if !digest.days.contains(&today) {
        return true;
    }
    let starts = parse(&digest.at);
    let ends = digest.every.and(digest.until.as_deref()).and_then(parse);
    starts.is_some_and(|starts| time < starts) || ends.is_some_and(|ends| time >= ends)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::routines::Schedule;
    use chrono::Utc;

    #[test]
    fn what_needs_you_shows_over_work_and_a_brief_over_sleep() {
        let on = Signs { on: true, ..Signs::default() };
        let cases = [
            (Signs { on: false, waiting: 2, working: true, ..on }, Mood::OffDuty),
            (Signs { waiting: 1, working: true, brief_unread: true, ..on }, Mood::NeedsYou),
            (Signs { urgent_unread: true, ..on }, Mood::NeedsYou),
            (Signs { problem: true, asleep: true, ..on }, Mood::NeedsYou),
            (Signs { working: true, brief_unread: true, ..on }, Mood::Working),
            (Signs { brief_unread: true, asleep: true, ..on }, Mood::BriefReady),
            (Signs { asleep: true, ..on }, Mood::Sleeping),
            (on, Mood::Done),
        ];
        for (signs, expected) in cases {
            assert_eq!(mood(signs), expected, "{signs:?}");
        }
    }

    #[test]
    fn each_persona_has_a_character_of_its_own() {
        let mut titles: Vec<&str> = PERSONAS.iter().map(|persona| persona.title).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), PERSONAS.len());
        for persona in PERSONAS {
            assert!(persona.title.starts_with("The ") && persona.title.len() <= 26, "{}", persona.title);
            // Its first words are changed with its name.
            assert!(persona.character.starts_with(&format!("You are {}, ", persona.name)), "{}", persona.key);
            assert_ne!(persona.sounds, "");
        }
    }

    #[test]
    fn it_sleeps_outside_its_digest_hours_and_in_quiet_hours_over_midnight() {
        // Monday 2026-12-21 and Saturday 2026-12-26.
        let at = |day: u32, hour: u32, minute: u32| {
            Utc.with_ymd_and_hms(2026, 12, day, hour, minute, 0).single().expect("a time")
        };
        let weekdays = NotifyPolicy::default(); // every hour 08:00 to 18:00, Monday to Friday
        assert!(asleep(&weekdays, &at(21, 7, 59)));
        assert!(!asleep(&weekdays, &at(21, 8, 0)));
        assert!(!asleep(&weekdays, &at(21, 17, 59)));
        assert!(asleep(&weekdays, &at(21, 18, 0)));
        assert!(asleep(&weekdays, &at(26, 12, 0)), "not its day");

        // Once a day: awake from its time to midnight, whatever `until` says.
        let once = NotifyPolicy {
            digest: Schedule { every: None, until: Some("10:00".into()), ..weekdays.digest.clone() },
            ..weekdays.clone()
        };
        assert!(!asleep(&once, &at(21, 23, 0)));

        let quiet = NotifyPolicy { quiet_hours: Some(["12:00".into(), "13:00".into()]), ..weekdays.clone() };
        assert!(asleep(&quiet, &at(21, 12, 30)));
        assert!(!asleep(&quiet, &at(21, 13, 0)));
        let night = NotifyPolicy {
            digest: Schedule { days: Day::ALL.to_vec(), at: "00:00".into(), every: None, until: None },
            quiet_hours: Some(["22:00".into(), "07:00".into()]),
            ..weekdays
        };
        assert!(asleep(&night, &at(21, 23, 0)));
        assert!(asleep(&night, &at(21, 6, 59)));
        assert!(!asleep(&night, &at(21, 7, 0)));
    }
}
