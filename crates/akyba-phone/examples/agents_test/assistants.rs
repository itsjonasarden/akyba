//! The assistants' scenarios: one assistant per agent, run headless by the Mac, through the phone
//! protocol, as the phone drives assistants. What it does with its agent's servers (reading, holding a
//! call, sorting what's new) is tested without the person's own setup, which nothing here may add a
//! server to: `crates/akyba/tests/assistant_clis.rs` runs the same CLIs in made-up homes.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Outcome, Run, TURN};

impl Run<'_> {
    /// This agent's assistant, made on first use and followed from then on.
    fn assistant(&mut self) -> Result<String, Outcome> {
        if let Some(id) = &self.assistant {
            return Ok(id.clone());
        }
        let assistant = json!({
            "id": "",
            "name": format!("Test {}", self.agent),
            "engine": {"agent": self.agent},
            "on": true,
        });
        let instructions = "Keep answers short.";
        self.phone.send(&json!({"type": "save_assistant", "assistant": assistant, "instructions": instructions}));
        let name = format!("Test {}", self.agent);
        let book = self
            .phone
            .take("assistant_book", Duration::from_secs(30), |book| {
                book["items"].as_array().into_iter().flatten().any(|item| item["assistant"]["name"] == name.as_str())
            })
            .ok_or(Outcome::Fail("the Mac never made the assistant".into()))?;
        let id = book["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["assistant"]["name"] == name.as_str())
            .and_then(|item| item["assistant"]["id"].as_str())
            .unwrap_or_default()
            .to_owned();
        self.phone.send(&json!({"type": "assistant_thread", "assistant": id, "follow": true}));
        self.assistant = Some(id.clone());
        Ok(id)
    }

    /// Waits for a message in the assistant's thread that `matches`, as the Mac sends them.
    fn heard(&mut self, id: &str, within: Duration, matches: impl Fn(&Value) -> bool) -> Option<Value> {
        self.phone.wait_for(within, |phone| {
            phone.inbox.iter().filter(|message| message["assistant"] == id).find_map(|message| {
                let many = message["messages"].as_array().cloned().unwrap_or_default();
                many.into_iter().chain(message.get("message").cloned()).find(|message| matches(message))
            })
        })
    }

    pub fn assistant_chat(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        self.phone
            .send(&json!({"type": "assistant_say", "assistant": id, "text": "Answer with the one word PINEAPPLE."}));
        self.heard(&id, TURN, |message| {
            message["from"] == "assistant"
                && message["text"].as_str().is_some_and(|text| text.to_uppercase().contains("PINEAPPLE"))
        })
        .map(drop)
        .ok_or(Outcome::Fail("no answer in the thread".into()))
    }

    pub fn assistant_rule(&mut self) -> Result<(), Outcome> {
        let id = self.assistant()?;
        let text = "From now on, never tell me about newsletters.";
        self.phone.send(&json!({"type": "assistant_say", "assistant": id, "text": text}));
        self.heard(&id, TURN, |message| message["card"]["kind"] == "learned")
            .ok_or(Outcome::Fail("it learned no rule".into()))?;
        self.phone.send(&json!({"type": "assistant_learned", "assistant": id}));
        let learned = self
            .phone
            .take("assistant_learned", Duration::from_secs(30), |_| true)
            .ok_or(Outcome::Fail("no rules came".into()))?;
        let rules = learned["rules"].as_array().cloned().unwrap_or_default();
        rules.iter().any(|rule| rule["on"] == true).then_some(()).ok_or(Outcome::Fail("the rule isn't on".into()))
    }
}
