//! The twelve personas an assistant can wear, and how it looks at any moment. Each persona is a
//! small pixel-art creature with its own default name, instructions and the sources it suggests;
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
    /// What it's told it does, to start with.
    pub instructions: &'static str,
}

/// The twelve, in the order they're offered.
pub const PERSONAS: [Persona; 12] = [
    Persona {
        key: "yin",
        name: "Yin",
        what: "Keeps an eye on everything",
        instructions: "You look after my day across everything you can read. Tell me at once only when \
            something can't wait: a person waiting on me, a deadline today, something broken. Put the \
            rest in the digest, shortest first.",
    },
    Persona {
        key: "spool",
        name: "Spool",
        what: "Prints the day's brief",
        instructions: "You write my briefs. Each digest is a short list per source: who, what, and \
            what they need from me. Leave out what needs nothing. Interrupt me only for what can't wait \
            until the next brief.",
    },
    Persona {
        key: "ping",
        name: "Ping",
        what: "Flies to what's urgent",
        instructions: "You watch for what's urgent and nothing else: messages that name me, requests \
            with a deadline today, anything marked urgent by someone I work with. Everything else can \
            wait for the digest.",
    },
    Persona {
        key: "cache",
        name: "Cache",
        what: "Remembers what was promised",
        instructions: "You keep track of what I promised and what was promised to me. When a message \
            asks me for something, note it; when a reply I'm waiting on arrives, tell me in the digest. \
            Remind me of anything I said I'd do today.",
    },
    Persona {
        key: "tab",
        name: "Tab",
        what: "Watches the tracker",
        instructions: "You watch the tracker. Tell me when an issue is assigned to me, when one I \
            follow changes status or gets a comment, and when something is blocked on me. Group the rest \
            by project in the digest.",
    },
    Persona {
        key: "socket",
        name: "Socket",
        what: "Connects many sources",
        instructions: "You read all my sources together and join what belongs together: a chat about \
            an issue, a mail about a meeting. Tell me about one thing once, with everything about it \
            side by side.",
    },
    Persona {
        key: "byte",
        name: "Byte",
        what: "Snaps at reviews",
        instructions: "You watch code reviews and builds. Tell me when a review is requested from me, \
            when my pull request gets comments or a failing check, and when a release goes out. The rest \
            goes in the digest.",
    },
    Persona {
        key: "relay",
        name: "Relay",
        what: "Carries the mail",
        instructions: "You read my mail. Sort it into what needs a reply from me, what's only for me to \
            know, and what can go. Draft short replies when one is obvious, for me to send. Tell me at \
            once only about mail that can't wait.",
    },
    Persona {
        key: "reel",
        name: "Reel",
        what: "Keeps the calendar",
        instructions: "You keep my calendar. Each morning, tell me the day's meetings and what to read \
            before each. Tell me at once when a meeting moves or is added today, and when two overlap.",
    },
    Persona {
        key: "chip",
        name: "Chip",
        what: "Stores links for later",
        instructions: "You keep the links, files and notes people send me, and the decisions made in \
            threads, so I can ask for them later. Mention in the digest what was shared, one line each.",
    },
    Persona {
        key: "amp",
        name: "Amp",
        what: "Listens to the channels",
        instructions: "You listen to my chat channels. Tell me at once when I'm mentioned or asked \
            something directly. In the digest, sum each busy channel up in a line or two: what was \
            decided and what's still open.",
    },
    Persona {
        key: "null",
        name: "Null",
        what: "Stays quiet",
        instructions: "You stay quiet. Say nothing unless something truly can't wait, and keep every \
            digest to the few things I'd regret missing. When in doubt, leave it out.",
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
    let today = Day::ALL[now.weekday().num_days_from_monday() as usize];
    if !digest.days.contains(&today) {
        return true;
    }
    let starts = parse(&digest.at);
    let ends = digest.every.and(digest.until.as_deref()).and_then(parse);
    starts.is_some_and(|starts| time < starts) || ends.is_some_and(|ends| time >= ends)
}

/// Where an assistant `side` points square stands in a window `room` big (width, height): where it
/// was put down (`spot`, its top left), or by default at `home` (see [`home`]), kept inside the
/// window either way, so a window made smaller brings it along. Points, from the window's top left.
#[must_use]
pub fn place(spot: Option<[f32; 2]>, room: [f32; 2], side: f32, home: [f32; 2]) -> [f32; 2] {
    let [x, y] = spot.unwrap_or(home);
    // A window smaller than the assistant keeps its top left in sight.
    [x.min(room[0] - side).max(0.), y.min(room[1] - side).max(0.)]
}

/// Where an assistant `side` points square stands by default: the bottom right of the panes' area
/// `area` (left, top, width, height), `clear` (right, bottom) in from its edges, so it covers neither
/// the status bar under the area nor the message box at a pane's foot. An area too small for it keeps
/// its top left inside.
#[must_use]
pub fn home(area: [f32; 4], side: f32, clear: [f32; 2]) -> [f32; 2] {
    let [left, top, width, height] = area;
    [(left + width - side - clear[0]).max(left), (top + height - side - clear[1]).max(top)]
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

    #[test]
    fn it_stands_in_the_corner_until_put_down_and_never_outside_the_window() {
        let room = [1600., 1000.];
        let home = [1472., 844.];
        assert_eq!(place(None, room, 112., home), home);
        assert_eq!(place(Some([300., 200.]), room, 112., home), [300., 200.]);
        assert_eq!(place(Some([1590., -20.]), room, 112., home), [1488., 0.], "dropped past the edges");
        assert_eq!(place(Some([300., 900.]), [800., 600.], 112., home), [300., 488.], "the window shrank");
        assert_eq!(place(None, [800., 600.], 112., home), [688., 488.], "home was in a bigger window");
        assert_eq!(place(None, [80., 80.], 112., home), [0., 0.]);
    }

    #[test]
    fn home_is_inside_the_panes_area_clear_of_its_foot() {
        // Panes from (4, 40), 1592 by 920: the status bar starts under 960.
        let area = [4., 40., 1592., 920.];
        assert_eq!(home(area, 112., [8., 104.]), [1476., 744.]);
        let [_, y] = home(area, 112., [8., 104.]);
        assert!(y + 112. <= 960. - 104., "the message box at a pane's foot stays clear");
        assert_eq!(home([4., 40., 100., 100.], 112., [8., 104.]), [4., 40.], "an area smaller than it");
    }
}
