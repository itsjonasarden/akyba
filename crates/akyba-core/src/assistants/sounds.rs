//! The sounds an assistant makes: each persona has its own for being petted, picked up and set down, and
//! for what it tells you. Which one an event makes is decided here, the same for every agent; the app plays
//! them, and a notification carries the file's name. The files are named `akyba-<persona>-<event>.caf`,
//! the same on the Mac and the iPhone.

use super::Assistant;
use super::persona::PERSONAS;
use super::service::Event;
use super::thread::{Card, From, Message};

/// What an assistant makes a sound for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sound {
    /// A click on it.
    Pet,
    /// Picked up, to be dragged.
    Pickup,
    /// Set down.
    Land,
    /// Something it ran finished: what you asked of it.
    Done,
    /// It tells you something ordinary.
    Notification,
    /// Something waits for your answer or your yes.
    NeedsYou,
    /// A digest is ready.
    BriefReady,
}

impl Sound {
    pub const ALL: [Self; 7] =
        [Self::Pet, Self::Pickup, Self::Land, Self::Done, Self::Notification, Self::NeedsYou, Self::BriefReady];

    /// The event's part of the file's name.
    #[must_use]
    pub fn event(self) -> &'static str {
        match self {
            Self::Pet => "pet",
            Self::Pickup => "pickup",
            Self::Land => "land",
            Self::Done => "done",
            Self::Notification => "notification",
            Self::NeedsYou => "needs-you",
            Self::BriefReady => "brief-ready",
        }
    }

    /// Its file for the persona `persona` (its key), as the app bundle and the phone have it.
    #[must_use]
    pub fn file(self, persona: &str) -> String {
        format!("akyba-{persona}-{}.caf", self.event())
    }

    /// The sound a message of the assistant's makes, if any. What waits for the person needs them, a
    /// digest is ready, an answer to what they asked is done, and the rest is news. Akyba's own lines (a job
    /// set, a rule learned) and small things alone (a reaction, a thanks) make none.
    #[must_use]
    pub fn of_message(message: &Message) -> Option<Self> {
        if message.from != From::Assistant {
            return None;
        }
        match &message.card {
            Some(Card::Draft { .. } | Card::Approval { .. } | Card::Urgent { .. } | Card::Connect { .. }) => {
                Some(Self::NeedsYou)
            }
            Some(Card::Brief { .. }) => Some(Self::BriefReady),
            Some(Card::Telling { needs_you: true, .. }) => Some(Self::NeedsYou),
            Some(Card::Learned { .. } | Card::Job { .. } | Card::Personality { .. }) => None,
            Some(Card::Telling { .. }) if message.text.trim().is_empty() => None,
            None if message.reply_to.is_some() => Some(Self::Done),
            Some(Card::Telling { .. } | Card::Reminder { .. } | Card::Noticed { .. }) | None => {
                Some(Self::Notification)
            }
        }
    }
}

/// The sound a notification of the service's makes: what can't wait and what's held for the person need
/// them, a digest is ready. What it says otherwise sounds as its message does (`Sound::of_message`).
#[must_use]
pub fn of_event(event: &Event) -> Option<Sound> {
    match event {
        Event::Urgent { .. } | Event::Action { .. } => Some(Sound::NeedsYou),
        Event::Brief { .. } => Some(Sound::BriefReady),
        Event::Said { .. } | Event::Working { .. } | Event::Changed { .. } => None,
    }
}

/// The one sound for news that came together, when it's several: what needs the person first, then a
/// digest, an answer, and other news. One assistant makes one sound at a time.
#[must_use]
pub fn loudest(sounds: impl IntoIterator<Item = Sound>) -> Option<Sound> {
    let rank = |sound: &Sound| match sound {
        Sound::NeedsYou => 0,
        Sound::BriefReady => 1,
        Sound::Done => 2,
        Sound::Notification => 3,
        Sound::Pet | Sound::Pickup | Sound::Land => 4,
    };
    sounds.into_iter().min_by_key(rank)
}

/// Whether an assistant's sounds are on: its own choice, else everyone's (`global`).
#[must_use]
pub fn on(global: bool, own: Option<bool>) -> bool {
    own.unwrap_or(global)
}

/// Whether a sound plays now: they're on and it isn't the assistant's quiet hours. What the person does
/// with it themselves (petting, dragging) sounds in quiet hours too: they're there.
#[must_use]
pub fn plays(sound: Sound, on: bool, quiet: bool) -> bool {
    on && (!quiet || matches!(sound, Sound::Pet | Sound::Pickup | Sound::Land))
}

/// What an assistant's notification sounds like, if it sounds at all: its persona's key beside the sound,
/// when its sounds are on (its own switch, else everyone's, `global`) and it isn't in quiet hours. An
/// assistant without one of the personas makes none.
#[must_use]
pub fn of_assistant(assistant: &Assistant, global: bool, sound: Sound, quiet: bool) -> Option<(&str, Sound)> {
    let persona = PERSONAS.iter().find(|persona| persona.key == assistant.persona)?;
    plays(sound, on(global, assistant.notify.sounds), quiet).then_some((persona.key, sound))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::persona::PERSONAS;

    fn said(card: Option<Card>, text: &str, reply_to: Option<u64>) -> Message {
        Message { id: 2, at: 0, from: From::Assistant, text: text.into(), card, state: None, reply_to }
    }

    #[test]
    fn every_persona_has_a_file_for_every_sound_named_the_same_on_the_mac_and_the_phone() {
        assert_eq!(Sound::NeedsYou.file("yin"), "akyba-yin-needs-you.caf");
        assert_eq!(Sound::BriefReady.file("null"), "akyba-null-brief-ready.caf");
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../akyba/assets/sounds");
        let mut files = 0;
        for persona in &PERSONAS {
            for sound in Sound::ALL {
                assert!(folder.join(sound.file(persona.key)).is_file(), "{}", sound.file(persona.key));
                files += 1;
            }
        }
        assert_eq!(std::fs::read_dir(&folder).expect("the sounds").count(), files, "no file left over");
    }

    #[test]
    fn what_waits_for_you_needs_you_a_digest_is_ready_an_answer_is_done_and_the_rest_is_news() {
        let telling = |needs_you| Card::Telling {
            source: "Desk".into(),
            from: "DM with Sam".into(),
            links: Vec::new(),
            needs_you,
            also: "a thanks from Lee.".into(),
        };
        let draft = Card::Draft { action: 1, to: "Sam".into(), text: "Yes.".into() };
        let brief = Card::Brief { sections: Vec::new(), muted: 0 };
        let job = Card::Job { change: 1, text: "Job set.".into() };
        for (message, sound) in [
            (said(Some(telling(true)), "Sam asks about the deploy.", None), Some(Sound::NeedsYou)),
            (said(Some(telling(false)), "Lee shipped it.", None), Some(Sound::Notification)),
            (said(Some(telling(false)), "", None), None),
            (said(Some(draft), "A draft to Sam", None), Some(Sound::NeedsYou)),
            (said(Some(brief), "Your digest.", None), Some(Sound::BriefReady)),
            (said(Some(job), "Job set.", None), None),
            (said(None, "Here's the list you asked for.", Some(1)), Some(Sound::Done)),
            (said(None, "The build is green.", None), Some(Sound::Notification)),
        ] {
            assert_eq!(Sound::of_message(&message), sound, "{message:?}");
        }
        let yours = Message { from: From::You, ..said(None, "Thanks!", None) };
        let akybas = Message { from: From::Akyba, ..said(None, "A run failed.", None) };
        assert_eq!((Sound::of_message(&yours), Sound::of_message(&akybas)), (None, None));
    }

    #[test]
    fn its_own_choice_wins_over_everyones_and_quiet_hours_keep_its_news_quiet() {
        assert!(on(true, None) && !on(false, None));
        assert!(!on(true, Some(false)) && on(false, Some(true)));
        assert!(plays(Sound::NeedsYou, true, false));
        assert!(!plays(Sound::NeedsYou, true, true) && !plays(Sound::Done, true, true));
        assert!(plays(Sound::Pet, true, true), "you're there when you pet it");
        assert!(!plays(Sound::Pet, false, false));
    }

    #[test]
    fn an_assistant_sounds_as_its_persona_when_its_sounds_are_on() {
        let mut yin: Assistant =
            serde_json::from_value(serde_json::json!({"id": "a", "name": "Yin", "persona": "yin"}))
                .expect("an assistant");
        assert_eq!(of_assistant(&yin, true, Sound::Done, false), Some(("yin", Sound::Done)));
        assert_eq!(of_assistant(&yin, false, Sound::Done, false), None, "everyone's are off");
        assert_eq!(of_assistant(&yin, true, Sound::Done, true), None, "quiet hours");
        yin.notify.sounds = Some(true);
        assert_eq!(of_assistant(&yin, false, Sound::Done, false), Some(("yin", Sound::Done)), "its own are on");
        yin.persona = "someone".into();
        assert_eq!(of_assistant(&yin, true, Sound::Done, false), None, "no persona, no sound");
    }

    #[test]
    fn a_notification_that_cant_wait_needs_you_and_a_digest_is_ready() {
        let urgent = Event::Urgent {
            assistant: "a".into(),
            name: "Yin".into(),
            title: "t".into(),
            body: "b".into(),
            message: 1,
        };
        let brief = Event::Brief { assistant: "a".into(), name: "Yin".into(), items: 3, message: 2 };
        assert_eq!((of_event(&urgent), of_event(&brief)), (Some(Sound::NeedsYou), Some(Sound::BriefReady)));
        assert_eq!(of_event(&Event::Changed { assistant: "a".into() }), None);
    }

    #[test]
    fn news_that_comes_together_makes_its_loudest_sound_once() {
        assert_eq!(loudest([Sound::Notification, Sound::NeedsYou, Sound::Done]), Some(Sound::NeedsYou));
        assert_eq!(loudest([Sound::Notification, Sound::Done]), Some(Sound::Done));
        assert_eq!(loudest([Sound::BriefReady, Sound::Done]), Some(Sound::BriefReady));
        assert_eq!(loudest([]), None);
    }
}
