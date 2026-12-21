//! What a Mac notification is about, carried in it so a click on it opens that and not only Akyba.
//! The notification keeps it as a string under `OPENS_KEY` in its `userInfo`; macOS hands it back
//! when the notification is clicked, after Akyba may have quit and started again.

/// The key in a notification's `userInfo` that holds what it opens.
pub const OPENS_KEY: &str = "akyba-opens";

/// What a click on a notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// An assistant's conversation (by its id), where what it announced waits: what couldn't wait,
    /// its digest, or a reply or call held for your yes.
    Assistant(String),
}

/// How an assistant's target starts, as its alerts are keyed (`assistant:asst-1`).
const ASSISTANT: &str = "assistant:";

impl Opens {
    /// The string the notification carries.
    #[must_use]
    pub fn to_info(&self) -> String {
        match self {
            Self::Assistant(id) => format!("{ASSISTANT}{id}"),
        }
    }

    /// What a notification's string names, or nothing for one this Akyba doesn't know (posted by a
    /// newer version, or a notification without one).
    #[must_use]
    pub fn parse(info: &str) -> Option<Self> {
        let id = info.strip_prefix(ASSISTANT)?.trim();
        (!id.is_empty()).then(|| Self::Assistant(id.to_owned()))
    }
}

/// The assistant Assistants opens on for a click on `clicked`'s notification: it, unless the
/// assistants have been read (`known`) and it isn't among them any more, deleted since it posted;
/// then none, and Assistants opens on its first. Before they're read it's trusted: a click can
/// start Akyba, and the window picks it once they're in.
#[must_use]
pub fn assistant_to_open<'a>(clicked: &str, known: Option<impl IntoIterator<Item = &'a str>>) -> Option<String> {
    let gone = known.is_some_and(|known| !known.into_iter().any(|id| id == clicked));
    (!gone).then(|| clicked.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assistant_comes_back_as_it_went() {
        let opens = Opens::Assistant("asst-1797000000".to_owned());
        assert_eq!(opens.to_info(), "assistant:asst-1797000000");
        assert_eq!(Opens::parse(&opens.to_info()), Some(opens));
    }

    #[test]
    fn a_string_it_doesnt_know_opens_nothing() {
        assert_eq!(Opens::parse(""), None);
        assert_eq!(Opens::parse("assistant:"), None);
        assert_eq!(Opens::parse("assistant:  "), None);
        assert_eq!(Opens::parse("tab-3"), None);
        assert_eq!(Opens::parse("pane:asst-1"), None);
    }

    #[test]
    fn a_known_assistant_is_opened() {
        let known = ["asst-1", "asst-2"];
        assert_eq!(assistant_to_open("asst-2", Some(known)), Some("asst-2".to_owned()));
    }

    #[test]
    fn a_deleted_assistant_opens_assistants_on_its_first() {
        assert_eq!(assistant_to_open("asst-9", Some(["asst-1", "asst-2"])), None);
        assert_eq!(assistant_to_open("asst-9", Some(Vec::<&str>::new())), None);
    }

    #[test]
    fn before_the_assistants_are_read_the_click_is_trusted() {
        assert_eq!(assistant_to_open("asst-9", None::<[&str; 0]>), Some("asst-9".to_owned()));
    }
}
