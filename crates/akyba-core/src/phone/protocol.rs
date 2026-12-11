//! What a phone and Akyba say over the phone's WebSocket. Text frames are JSON messages tagged by
//! `type`; binary frames are a pane's terminal bytes, with the pane named in front ([`frame`]).
//!
//! A phone asks for the panes (`list`), opens one (`attach`): Akyba answers `attached` with the
//! terminal's size, then the bytes that draw its screen as it is, then its output as it comes.

use serde::{Deserialize, Serialize};

use crate::agent_state::AgentState;

/// What a phone asks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromPhone {
    /// The panes open on the Mac.
    List,
    /// A pane's screen and output, with the phone's own size in cells.
    Attach { pane: String, cols: u16, rows: u16 },
    /// No more of a pane's output.
    Detach { pane: String },
}

/// What Akyba tells a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToPhone {
    Panes {
        panes: Vec<Pane>,
    },
    /// The pane is the phone's to watch; its screen follows, drawn at this size.
    Attached {
        pane: String,
        cols: u16,
        rows: u16,
    },
    /// The pane's terminal changed size; what follows is drawn at the new one.
    Resized {
        pane: String,
        cols: u16,
        rows: u16,
    },
    /// The pane closed, or isn't there.
    Closed {
        pane: String,
    },
}

/// One pane, as the phone lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pane {
    pub id: String,
    /// The repo's folder name, which the list groups by.
    pub repo: String,
    pub name: String,
    pub state: &'static str,
}

/// An agent's state as the phone names it.
pub fn state_name(state: AgentState) -> &'static str {
    match state {
        AgentState::Shell => "shell",
        AgentState::Idle => "idle",
        AgentState::Working => "working",
        AgentState::NeedsYou => "needs_you",
        AgentState::YourTurn => "your_turn",
        AgentState::Error => "error",
    }
}

/// A pane's bytes as one binary frame: the length of the pane's id (one byte), the id, the bytes.
pub fn frame(pane: &str, bytes: &[u8]) -> Vec<u8> {
    let id = &pane.as_bytes()[..pane.len().min(255)];
    let mut frame = Vec::with_capacity(1 + id.len() + bytes.len());
    frame.push(u8::try_from(id.len()).unwrap_or(u8::MAX));
    frame.extend_from_slice(id);
    frame.extend_from_slice(bytes);
    frame
}

/// The pane and bytes of a binary frame; `None` when it's too short or the id isn't text.
pub fn unframe(frame: &[u8]) -> Option<(&str, &[u8])> {
    let (&length, rest) = frame.split_first()?;
    let length = usize::from(length);
    let id = std::str::from_utf8(rest.get(..length)?).ok()?;
    Some((id, &rest[length..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_phones_send() {
        let read = |json: &str| serde_json::from_str::<FromPhone>(json).ok();
        assert_eq!(read(r#"{"type":"list"}"#), Some(FromPhone::List));
        assert_eq!(
            read(r#"{"type":"attach","pane":"1-2","cols":44,"rows":30}"#),
            Some(FromPhone::Attach { pane: "1-2".into(), cols: 44, rows: 30 })
        );
        assert_eq!(read(r#"{"type":"detach","pane":"1-2"}"#), Some(FromPhone::Detach { pane: "1-2".into() }));
        assert_eq!(read(r#"{"type":"rm -rf"}"#), None);
        assert_eq!(read("not json"), None);
    }

    #[test]
    fn writes_what_phones_read() {
        let panes = ToPhone::Panes {
            panes: vec![Pane { id: "1-2".into(), repo: "acme-web".into(), name: "ABC-123".into(), state: "working" }],
        };
        assert_eq!(
            serde_json::to_string(&panes).expect("serialises"),
            r#"{"type":"panes","panes":[{"id":"1-2","repo":"acme-web","name":"ABC-123","state":"working"}]}"#
        );
        let attached = ToPhone::Attached { pane: "1-2".into(), cols: 80, rows: 24 };
        assert_eq!(
            serde_json::to_string(&attached).expect("serialises"),
            r#"{"type":"attached","pane":"1-2","cols":80,"rows":24}"#
        );
    }

    #[test]
    fn frames_and_unframes_a_panes_bytes() {
        let framed = frame("12-3", b"\x1b[1mhi");
        assert_eq!(unframe(&framed), Some(("12-3", b"\x1b[1mhi".as_slice())));
        assert_eq!(unframe(&frame("1-1", b"")), Some(("1-1", b"".as_slice())));
        assert_eq!(unframe(&[]), None);
        assert_eq!(unframe(&[5, b'a']), None);
    }
}
