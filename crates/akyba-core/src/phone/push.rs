//! Pushes to phones that aren't open: a notification when an agent starts needing you, finishes or
//! fails, and the Live Activity's state. They go through Akyba's relay (`relay/`) to Apple.
//!
//! A notification's words are sealed with a key the phone gave this Mac (AES-256-GCM), so the relay
//! and Apple carry only "An agent needs you"; the phone opens the rest. The Live Activity's state
//! can't be sealed (the system draws it, no app code runs), so it holds counts and the pane's name.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aes_gcm::aead::Aead as _;
use aes_gcm::{Aes256Gcm, KeyInit as _};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agents::state::AgentState;
use crate::assistants::sounds::Sound;

/// Where a phone's pushes go, as it registered them: the relay's handles and its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Targets {
    /// Notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Updates to the Live Activity running now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// Starting a Live Activity while the app is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity_start: Option<String>,
    /// The key notifications are sealed with, 32 bytes in base64.
    #[serde(default)]
    pub key: String,
    /// The phone's own switches (Settings → Notifications there): notifications when an agent needs
    /// you, its turn failing among them, and when it's your turn. On until the phone says.
    #[serde(default = "on")]
    pub needs_you: bool,
    #[serde(default = "on")]
    pub your_turn: bool,
    /// When an assistant has news; as `needs_you` until the phone has a switch for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistants: Option<bool>,
}

fn on() -> bool {
    true
}

impl Default for Targets {
    fn default() -> Self {
        Self {
            device: None,
            activity: None,
            activity_start: None,
            key: String::new(),
            needs_you: true,
            your_turn: true,
            assistants: None,
        }
    }
}

impl Targets {
    /// Takes the phone's switches as it sent them: one it didn't send stays as it was, so a phone
    /// too old to have them keeps both kinds on.
    pub fn choose(&mut self, needs_you: Option<bool>, your_turn: Option<bool>, assistants: Option<bool>) {
        self.needs_you = needs_you.unwrap_or(self.needs_you);
        self.your_turn = your_turn.unwrap_or(self.your_turn);
        self.assistants = assistants.or(self.assistants);
    }

    /// Whether the phone wants an alert of `kind`, by its switch for it: a failed turn goes with
    /// needing you, as on the Mac.
    #[must_use]
    pub fn wants(&self, kind: &str) -> bool {
        match kind {
            "your_turn" => self.your_turn,
            ASSISTANT => self.assistants.unwrap_or(self.needs_you),
            _ => self.needs_you,
        }
    }
}

/// A pane as pushes see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneView {
    pub id: String,
    pub name: String,
    pub state: AgentState,
    /// What it waits for, in words.
    pub waiting: Option<String>,
    /// Whether what it waits for is a permission, which Yes or No answers. A question (choices)
    /// isn't: its answer is one of its choices, in the pane.
    pub answerable: bool,
}

/// A notification to send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alert {
    pub pane: String,
    /// `needs_you`, `your_turn` or `failed`: the only thing the relay and Apple see.
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    /// Yes and No on the notification answer it: only a permission. This Mac's own; the phone reads
    /// the category instead.
    #[serde(skip)]
    pub answerable: bool,
    /// An assistant's own sound (`akyba-<persona>-<event>.caf`), sealed with the rest: the relay and Apple
    /// hear only the default one. None when its sounds are off, and for a pane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

impl Alert {
    /// What shows when the phone can't open the sealed words: what happened, not to what.
    fn plain(&self) -> &'static str {
        match self.kind {
            "needs_you" => "An agent needs you.",
            "your_turn" => "An agent is done.",
            ASSISTANT => "An assistant has news.",
            _ => "An agent's turn failed.",
        }
    }
}

/// An assistant's alerts' kind, beside a pane's.
pub const ASSISTANT: &str = "assistant";

/// What an assistant's alerts are keyed by where a pane's id would be (`assistant:asst-1`): its
/// notifications replace each other, and it notifies once until someone reads its thread.
#[must_use]
pub fn assistant_key(assistant: &str) -> String {
    format!("assistant:{assistant}")
}

/// A notification from an assistant: something urgent, its digest, or an action waiting. `sound` is its
/// persona's key and what the notification is, when its sounds are on.
#[must_use]
pub fn assistant_alert(assistant: &str, title: &str, body: &str, sound: Option<(&str, Sound)>) -> Alert {
    Alert {
        pane: assistant_key(assistant),
        kind: ASSISTANT,
        title: title.to_owned(),
        body: body.to_owned(),
        answerable: false,
        sound: sound.map(|(persona, sound)| sound.file(persona)),
    }
}

/// The notifications what changed calls for: a pane that now needs you, has finished its turn, or
/// failed. `before` is each pane's state when last looked at; a pane not in it is new and says
/// nothing yet.
pub fn alerts<S: std::hash::BuildHasher>(before: &HashMap<String, AgentState, S>, now: &[PaneView]) -> Vec<Alert> {
    now.iter()
        .filter_map(|pane| {
            let was = *before.get(&pane.id)?;
            if was == pane.state {
                return None;
            }
            let waiting = pane.waiting.clone().filter(|text| !text.is_empty());
            let (kind, title, body) = match pane.state {
                AgentState::NeedsYou => (
                    "needs_you",
                    format!("{} needs you", pane.name),
                    waiting.unwrap_or_else(|| "It's waiting for you.".to_owned()),
                ),
                AgentState::YourTurn => (
                    "your_turn",
                    format!("{} is done", pane.name),
                    waiting.unwrap_or_else(|| "It's your turn.".to_owned()),
                ),
                AgentState::Error => (
                    "failed",
                    format!("{} failed", pane.name),
                    waiting.unwrap_or_else(|| "The turn failed.".to_owned()),
                ),
                AgentState::Shell | AgentState::Idle | AgentState::Working => return None,
            };
            let answerable = pane.state == AgentState::NeedsYou && pane.answerable;
            Some(Alert { pane: pane.id.clone(), kind, title, body, answerable, sound: None })
        })
        .collect()
}

/// The notification Apple carries: a plain line, and the real one sealed for the phone. The phone
/// opens it in its notification extension; if it can't, the plain line shows.
pub fn alert_payload(key: &str, alert: &Alert, mac: &str) -> Option<Value> {
    let sealed = seal(key, &serde_json::to_vec(alert).ok()?)?;
    Some(json!({
        "aps": {
            "alert": { "title": "Akyba", "body": alert.plain() },
            "mutable-content": 1,
            "sound": "default",
            "thread-id": alert.pane,
            // A permission gets Yes and No on the notification itself; anything else (a question
            // and its choices among them) opens the pane.
            "category": if alert.answerable { "akyba.needs-you" } else { "akyba.agent" },
        },
        "pane": alert.pane,
        "mac": mac,
        "kind": alert.kind,
        "sealed": sealed,
    }))
}

/// What makes a pane's notifications replace each other on the phone, rather than pile up: Apple
/// shows only the newest with the same collapse id. The pane's id; none past the 64 bytes Apple
/// takes, which a pane's id never reaches.
pub fn collapse_id(alert: &Alert) -> Option<&str> {
    Some(alert.pane.as_str()).filter(|pane| !pane.is_empty() && pane.len() <= 64)
}

/// The Live Activity's state, as the app's `AgentsActivity.ContentState` reads it.
pub fn activity_state(panes: &[PaneView]) -> Value {
    let needing: Vec<&PaneView> =
        panes.iter().filter(|pane| matches!(pane.state, AgentState::NeedsYou | AgentState::Error)).collect();
    let focus = needing.first().copied().or_else(|| panes.iter().find(|pane| pane.state == AgentState::YourTurn));
    json!({
        "needsYou": needing.len(),
        "working": panes.iter().filter(|pane| pane.state == AgentState::Working).count(),
        "yourTurn": panes.iter().filter(|pane| pane.state == AgentState::YourTurn).count(),
        "focus": focus.map(|pane| json!({
            "paneID": pane.id,
            "name": pane.name,
            "text": pane.waiting.clone().unwrap_or_default(),
            "needsYou": matches!(pane.state, AgentState::NeedsYou | AgentState::Error),
        })),
    })
}

/// Whether the state shows anything to keep a Live Activity for.
pub fn activity_is_busy(state: &Value) -> bool {
    ["needsYou", "working", "yourTurn"].iter().any(|key| state[key].as_u64().unwrap_or(0) > 0)
}

/// An update to (or the end of) the Live Activity running on the phone.
pub fn activity_update(state: &Value, now: u64) -> Value {
    let event = if activity_is_busy(state) { "update" } else { "end" };
    json!({ "aps": { "timestamp": now, "event": event, "content-state": state } })
}

/// Starts a Live Activity on a phone whose app is closed.
pub fn activity_start(mac: &str, state: &Value, now: u64) -> Value {
    json!({
        "aps": {
            "timestamp": now,
            "event": "start",
            "attributes-type": "AgentsActivity",
            "attributes": { "mac": mac },
            "content-state": state,
            "alert": { "title": "Akyba", "body": "Your agents are at work." },
        }
    })
}

/// Paces Live Activity updates: Apple gives an app a budget of them. A change goes out at once
/// when something newly needs you, else at most every `EVERY`, the latest state winning.
#[derive(Debug, Default)]
pub struct Pacer {
    sent: Option<(Value, Instant)>,
    waiting: Option<Value>,
}

impl Pacer {
    pub const EVERY: Duration = Duration::from_secs(10);

    /// Takes the state now; returns it when it should go out now.
    pub fn offer(&mut self, state: Value, now: Instant) -> Option<Value> {
        let Some((last, at)) = &self.sent else { return Some(self.send(state, now)) };
        if *last == state {
            self.waiting = None;
            return None;
        }
        let more_need_you = state["needsYou"].as_u64() > last["needsYou"].as_u64();
        if more_need_you || now.duration_since(*at) >= Self::EVERY {
            return Some(self.send(state, now));
        }
        self.waiting = Some(state);
        None
    }

    /// The state held back, once it may go.
    pub fn due(&mut self, now: Instant) -> Option<Value> {
        let at = self.sent.as_ref().map(|(_, at)| *at)?;
        if now.duration_since(at) < Self::EVERY {
            return None;
        }
        let state = self.waiting.take()?;
        Some(self.send(state, now))
    }

    fn send(&mut self, state: Value, now: Instant) -> Value {
        self.sent = Some((state.clone(), now));
        self.waiting = None;
        state
    }
}

/// `plain` sealed with `key` (32 bytes, base64): the nonce, the ciphertext and its tag, in base64,
/// as `CryptoKit`'s `AES.GCM.SealedBox(combined:)` reads it.
pub fn seal(key: &str, plain: &[u8]) -> Option<String> {
    let key = STANDARD.decode(key).ok()?;
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    let mut nonce = [0_u8; 12];
    getrandom::fill(&mut nonce).ok()?;
    let sealed = cipher.encrypt(&nonce.into(), plain).ok()?;
    let mut combined = nonce.to_vec();
    combined.extend(sealed);
    Some(STANDARD.encode(combined))
}

/// Opens what [`seal`] sealed; for tests, and for anything that needs to check.
pub fn open(key: &str, sealed: &str) -> Option<Vec<u8>> {
    let key = STANDARD.decode(key).ok()?;
    let combined = STANDARD.decode(sealed).ok()?;
    let (nonce, rest) = combined.split_at_checked(12)?;
    let nonce: [u8; 12] = nonce.try_into().ok()?;
    Aes256Gcm::new_from_slice(&key).ok()?.decrypt(&nonce.into(), rest).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_that_sends_no_switches_gets_both_kinds() {
        // A phone from before the switches (1.0.2) never sends them, and a phone saved by an older
        // Mac has none in the file: both mean both kinds on.
        let mut saved: Targets = serde_json::from_str(r#"{"device":"h1","key":"k"}"#).expect("reads");
        saved.choose(None, None, None);
        assert!(saved.needs_you && saved.your_turn);
        saved.choose(None, Some(false), None);
        assert!(saved.needs_you && !saved.your_turn, "one sent changes only that one");
        saved.choose(None, None, None);
        assert!(!saved.your_turn, "none sent keeps what was chosen");
    }

    #[test]
    fn a_phone_gets_only_the_kinds_it_switched_on() {
        let before: Targets = serde_json::from_str(r#"{"device":"h1","key":"k"}"#).expect("reads");
        assert!(before.wants("needs_you") && before.wants("your_turn") && before.wants("failed"), "on until it says");
        let only_needs_you = Targets { your_turn: false, ..before.clone() };
        assert!(only_needs_you.wants("needs_you") && only_needs_you.wants("failed"));
        assert!(!only_needs_you.wants("your_turn"));
        let only_your_turn = Targets { needs_you: false, ..before };
        assert!(only_your_turn.wants("your_turn"));
        assert!(!only_your_turn.wants("needs_you") && !only_your_turn.wants("failed"));
    }

    fn pane(id: &str, state: AgentState, waiting: Option<&str>) -> PaneView {
        PaneView {
            id: id.into(),
            name: format!("ABC-{id}"),
            state,
            waiting: waiting.map(str::to_owned),
            answerable: state == AgentState::NeedsYou,
        }
    }

    const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

    #[test]
    fn notifies_when_an_agent_needs_you_finishes_or_fails() {
        let before: HashMap<String, AgentState> = [
            ("1".to_owned(), AgentState::Working),
            ("2".to_owned(), AgentState::Working),
            ("3".to_owned(), AgentState::Working),
            ("4".to_owned(), AgentState::NeedsYou),
        ]
        .into();
        let now = [
            pane("1", AgentState::NeedsYou, Some("Bash: pnpm db:migrate")),
            pane("2", AgentState::YourTurn, None),
            pane("3", AgentState::Working, None),
            pane("4", AgentState::NeedsYou, Some("still asking")),
            pane("5", AgentState::NeedsYou, None),
        ];
        let alerts = alerts(&before, &now);
        assert_eq!(
            alerts,
            vec![
                Alert {
                    pane: "1".into(),
                    kind: "needs_you",
                    title: "ABC-1 needs you".into(),
                    body: "Bash: pnpm db:migrate".into(),
                    answerable: true,
                    sound: None,
                },
                Alert {
                    pane: "2".into(),
                    kind: "your_turn",
                    title: "ABC-2 is done".into(),
                    body: "It's your turn.".into(),
                    answerable: false,
                    sound: None,
                },
            ],
            "a pane that already needed you, or is new, says nothing"
        );
    }

    #[test]
    fn only_a_permission_gets_yes_and_no() {
        let before: HashMap<String, AgentState> =
            [("1".into(), AgentState::Working), ("2".into(), AgentState::Working)].into();
        let question =
            PaneView { answerable: false, ..pane("2", AgentState::NeedsYou, Some("Which notes go in 0.7?")) };
        let now = [pane("1", AgentState::NeedsYou, Some("Bash: rm -rf build")), question];
        let found = alerts(&before, &now);
        let category =
            |alert: &Alert| alert_payload(KEY, alert, "Studio").expect("a payload")["aps"]["category"].clone();
        assert_eq!(category(&found[0]), "akyba.needs-you", "a permission: Yes and No");
        assert_eq!(category(&found[1]), "akyba.agent", "a question: no buttons, a tap opens the pane");
        assert_eq!(found[1].body, "Which notes go in 0.7?", "the question itself, in its words");
        assert_eq!(found[1].kind, "needs_you", "still an agent that needs you");
    }

    #[test]
    fn seals_the_words_so_only_the_phone_reads_them() {
        let alert = Alert {
            pane: "1".into(),
            kind: "needs_you",
            title: "ABC-1 needs you".into(),
            body: "Bash: rm -rf build".into(),
            answerable: true,
            sound: None,
        };
        let payload = alert_payload(KEY, &alert, "Studio").expect("a payload");
        let text = payload.to_string();
        assert!(!text.contains("rm -rf"), "{text}");
        assert_eq!(payload["aps"]["mutable-content"], 1);
        assert_eq!(payload["aps"]["category"], "akyba.needs-you");
        assert_eq!(payload["mac"], "Studio");
        assert_eq!(payload["aps"]["alert"]["body"], "An agent needs you.");
        assert_eq!(payload["pane"], "1");
        let opened = open(KEY, payload["sealed"].as_str().expect("sealed")).expect("opens");
        assert_eq!(serde_json::from_slice::<Value>(&opened).expect("json")["body"], "Bash: rm -rf build");
        assert_eq!(
            open("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", payload["sealed"].as_str().expect("sealed")),
            None
        );
        assert_eq!(alert_payload("not a key", &alert, "Studio"), None);
    }

    #[test]
    fn a_panes_notifications_replace_each_other() {
        let alert = |pane: &str| Alert {
            pane: pane.into(),
            kind: "your_turn",
            title: "ABC-1 is done".into(),
            body: String::new(),
            answerable: false,
            sound: None,
        };
        assert_eq!(collapse_id(&alert("4294967297-12")), Some("4294967297-12"), "the pane's id");
        assert_eq!(collapse_id(&alert("")), None);
        assert_eq!(collapse_id(&alert(&"9".repeat(65))), None, "longer than Apple takes");
    }

    /// The same sealed words the iPhone app's tests open (`PushTests`): one format on both sides.
    #[test]
    fn opens_the_vector_the_phone_opens_too() {
        let sealed = "BwcHBwcHBwcHBwcHdEjWPQFq9c7krD6yon3W8Mgy6VGy1e98m98tpX2xRzkLZoUX9SyRsDjc4L+BOugUiGjdLLDFcivkh5TAQZrhnyHc0girikuyJOEXMInzffqgWmhN38k5VZtfRSMvaAnvWraLAj4h+zO78qcY";
        let opened = open(KEY, sealed).expect("opens");
        assert_eq!(
            String::from_utf8(opened).expect("text"),
            r#"{"pane":"1-2","kind":"needs_you","title":"ABC-123 needs you","body":"Bash: pnpm db:migrate"}"#
        );
    }

    #[test]
    fn describes_the_live_activity_as_the_app_reads_it() {
        let panes = [
            pane("1", AgentState::Working, None),
            pane("2", AgentState::NeedsYou, Some("Bash: pnpm test")),
            pane("3", AgentState::YourTurn, None),
        ];
        let state = activity_state(&panes);
        assert_eq!(
            state,
            json!({"needsYou": 1, "working": 1, "yourTurn": 1,
                   "focus": {"paneID": "2", "name": "ABC-2", "text": "Bash: pnpm test", "needsYou": true}})
        );
        assert_eq!(activity_update(&state, 7)["aps"]["event"], "update");
        let idle = activity_state(&[pane("1", AgentState::Shell, None)]);
        assert_eq!(activity_update(&idle, 7)["aps"]["event"], "end");
        assert_eq!(activity_start("Studio", &state, 7)["aps"]["attributes"]["mac"], "Studio");
    }

    #[test]
    fn paces_live_activity_updates() {
        let start = Instant::now();
        let mut pacer = Pacer::default();
        let state = |needs: u64, working: u64| json!({"needsYou": needs, "working": working, "yourTurn": 0});
        assert!(pacer.offer(state(0, 1), start).is_some(), "the first goes out");
        assert!(pacer.offer(state(0, 1), start).is_none(), "the same state doesn't");
        assert!(pacer.offer(state(0, 2), start + Duration::from_secs(1)).is_none(), "held back");
        assert!(pacer.offer(state(1, 2), start + Duration::from_secs(2)).is_some(), "needing you goes at once");
        assert!(pacer.offer(state(1, 3), start + Duration::from_secs(3)).is_none());
        assert_eq!(pacer.due(start + Duration::from_secs(5)), None, "not yet");
        assert_eq!(pacer.due(start + Duration::from_secs(13)), Some(state(1, 3)), "the latest, once it may");
        assert_eq!(pacer.due(start + Duration::from_secs(30)), None, "nothing waiting");
    }

    #[test]
    fn an_assistant_notifies_once_until_its_thread_is_read_under_its_own_key() {
        let alert =
            assistant_alert("asst-1797000000", "Spool: ABC-123 is down", "sam@example.com wrote at 09:00.", None);
        assert_eq!(collapse_id(&alert), Some("assistant:asst-1797000000"));
        let mut unseen = super::super::quiet::Unseen::default();
        assert_eq!(unseen.pass(vec![alert.clone()]).len(), 1);
        assert!(unseen.pass(vec![alert.clone()]).is_empty(), "once until seen");
        unseen.seen(&assistant_key("asst-1797000000"));
        assert_eq!(unseen.pass(vec![alert.clone()]).len(), 1);
        let key = STANDARD.encode([7u8; 32]);
        let payload = alert_payload(&key, &alert, "Studio").expect("sealed");
        assert_eq!(payload["aps"]["alert"]["body"], "An assistant has news.", "only that, unsealed");
        let mut targets = Targets::default();
        assert!(targets.wants(ASSISTANT), "on until the phone says");
        targets.choose(Some(false), None, None);
        assert!(!targets.wants(ASSISTANT), "an older phone's needs-you switch is the one it has");
        targets.choose(None, None, Some(true));
        assert!(targets.wants(ASSISTANT) && !targets.wants("needs_you"), "then one of its own");
    }

    #[test]
    fn an_assistants_sound_is_sealed_and_apple_hears_the_default() {
        let sounding = assistant_alert("asst-1", "Spool: ABC-123 is down", "It is.", Some(("spool", Sound::NeedsYou)));
        assert_eq!(serde_json::to_value(&sounding).expect("JSON")["sound"], "akyba-spool-needs-you.caf");
        let quiet = assistant_alert("asst-1", "Spool: ABC-123 is down", "It is.", None);
        assert!(serde_json::to_value(&quiet).expect("JSON").get("sound").is_none(), "its sounds are off");
        let key = STANDARD.encode([7u8; 32]);
        let payload = alert_payload(&key, &sounding, "Studio").expect("sealed");
        assert_eq!(payload["aps"]["sound"], "default", "the character stays sealed");
        assert!(!payload.to_string().contains("spool"), "{payload}");
    }
}
