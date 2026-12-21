//! The twelve personas an assistant can wear, and how it looks at any moment. Each persona is a
//! small pixel-art creature with its own default name and an example of what it could do;
//! the art itself lives with the app. What an assistant shows (its mood) comes from what it's doing
//! and what waits for you, the same for every agent that runs it.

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
    /// What it is, in a few words, under its name where personas are picked.
    pub what: &'static str,
    /// What a person could tell it that it does, as an example of a real day, a line for each thing.
    pub example: &'static str,
}

/// The twelve, in the order they're offered.
pub const PERSONAS: [Persona; 12] = [
    Persona {
        key: "yin",
        name: "Yin",
        what: "Keeps an eye on everything",
        example: "Every weekday at nine, tell me what needs me today, shortest first.\n\
            Tell me at once when someone waits on me or something breaks.\n\
            Quiet from ten at night to seven.",
    },
    Persona {
        key: "spool",
        name: "Spool",
        what: "Prints the day's brief",
        example: "Every weekday at eight, a short brief: what came in and what it needs from me.\n\
            One more at five with what's still open.\n\
            Leave out what needs nothing.",
    },
    Persona {
        key: "ping",
        name: "Ping",
        what: "Flies to what's urgent",
        example: "Tell me when a message names me or asks for something today.\n\
            Nothing else, and nothing from ten at night to seven.",
    },
    Persona {
        key: "cache",
        name: "Cache",
        what: "Remembers what was promised",
        example: "Note what I promise and what's promised to me.\n\
            At four on weekdays, remind me of what I said I'd do today.\n\
            Tell me when a reply I wait for arrives.",
    },
    Persona {
        key: "tab",
        name: "Tab",
        what: "Watches the tracker",
        example: "Tell me when an issue is assigned to me or blocked on me.\n\
            Every weekday at nine, what's on my list, by project.",
    },
    Persona {
        key: "socket",
        name: "Socket",
        what: "Connects many sources",
        example: "Every weekday at nine, one brief of my mail, chat and issues.\n\
            Put what belongs together side by side, and tell me each thing once.",
    },
    Persona {
        key: "byte",
        name: "Byte",
        what: "Snaps at reviews",
        example: "Tell me when a review is requested from me.\n\
            Tell me when a check fails on my pull request.\n\
            Every weekday at ten, the reviews that still wait.",
    },
    Persona {
        key: "relay",
        name: "Relay",
        what: "Carries the mail",
        example: "Tell me about mail that can't wait.\n\
            At noon on weekdays, what needs a reply.\n\
            Draft the short replies that are obvious, for me to send.",
    },
    Persona {
        key: "reel",
        name: "Reel",
        what: "Keeps the calendar",
        example: "Every weekday at eight, the day's meetings and what to read before each.\n\
            Tell me when one moves, is added today, or two overlap.",
    },
    Persona {
        key: "chip",
        name: "Chip",
        what: "Stores links for later",
        example: "Keep the links and decisions people send me, so I can ask for them later.\n\
            On Fridays at four, list what was shared this week, a line each.",
    },
    Persona {
        key: "amp",
        name: "Amp",
        what: "Listens to the channels",
        example: "Tell me when I'm mentioned or asked something directly.\n\
            Every weekday at five, each busy channel in a line or two.\n\
            Say what was decided and what's still open.",
    },
    Persona {
        key: "null",
        name: "Null",
        what: "Stays quiet",
        example: "Tell me only what truly can't wait.\n\
            On Friday at four, the few things I'd regret missing.\n\
            When in doubt, leave it out.",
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

    /// An empty field shows the example, and cuts a line that doesn't fit it.
    #[test]
    fn every_example_fits_its_field() {
        for persona in PERSONAS {
            let lines: Vec<&str> = persona.example.lines().collect();
            assert!((2..=3).contains(&lines.len()), "{}", persona.key);
            assert!(lines.iter().all(|line| line.len() <= 80 && line.ends_with('.')), "{}: {lines:?}", persona.key);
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
