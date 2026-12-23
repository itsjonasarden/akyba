//! Machines: this Mac's Akyba linked to another Mac's, which it reaches over the person's own
//! tailnet and talks to as a phone does (`phone::protocol`). Here is what needs no network: the
//! invitation a link starts from, what's kept of each linked Mac, and the first words of a link.

pub mod devices;
pub mod identity;
pub mod ports;
pub mod servers;
pub mod shared_env;
pub mod shell_env;
pub mod simulator;
pub mod transfer;

use serde::{Deserialize, Serialize};

use crate::phone::pairing::DeviceKind;
use crate::phone::protocol::FromPhone;
use crate::phone::remote::FromMac;
use crate::phone::stats::Machine;

/// Where another Mac is and how to get in: the link its Settings → Devices shows
/// (`akyba://add?host=…&port=…&name=…&code=…`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub host: String,
    pub port: u16,
    pub name: String,
    /// The pairing code, which lets this Mac in without anyone clicking Allow over there.
    pub code: Option<String>,
}

impl Invitation {
    /// Reads the link; None for anything that isn't one, or has no host.
    pub fn read(link: &str) -> Option<Self> {
        let query = link.trim().strip_prefix("akyba://add?")?;
        let (mut host, mut port, mut name, mut code) = (None, None, None, None);
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = decode(value)?;
            match key {
                "host" => host = Some(value),
                "port" => port = value.parse().ok(),
                "name" => name = Some(value),
                "code" => code = Some(value).filter(|code| !code.is_empty()),
                _ => {}
            }
        }
        let host = host.filter(|host| !host.is_empty())?;
        Some(Self {
            name: name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| host.clone()),
            host,
            port: port.unwrap_or(7377),
            code,
        })
    }
}

/// Undoes percent-encoding; None for an escape that isn't one, or bytes that aren't UTF-8.
fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// A Mac this one is linked to, as kept in the data folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linked {
    /// What it's called here: its own name, as it last said.
    pub name: String,
    /// Where it is on the tailnet, and its port.
    pub host: String,
    pub port: u16,
    /// The token it gave once it let this Mac in; none until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Its id, once it said it: two Macs of the same name stay two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// Every linked Mac, in the order they were linked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub machines: Vec<Linked>,
}

/// Where a link stands, in words for Settings and the machine's chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    Connecting,
    /// Waiting for someone at the other Mac to click Allow.
    Asking,
    Linked,
    /// The other Mac said no, or removed this one; nothing more is tried until it's asked again.
    Refused,
    /// Not reachable now (asleep, off the network); tried again on its own.
    Away(String),
}

/// What the link should do after hearing something.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Send(FromPhone),
    /// Keep this token for the next time.
    Keep(String),
    /// Forget the token: the other Mac no longer knows it.
    Forget,
    Stand(Standing),
    /// The other Mac's name and which Mac it is.
    Welcomed {
        name: String,
        machine: Option<Machine>,
        /// Whether it takes files and folders exactly as they are.
        exact: bool,
        /// Whether it can put groups in another order.
        move_group: bool,
        /// Whether it says what came of a message.
        delivery: bool,
    },
}

/// The first words of a link and the answers to what the other Mac says about pairing. Everything
/// else it says (panes, screens, stats) is the app's to handle.
#[derive(Debug, Clone)]
pub struct Greeting {
    /// This Mac's name, as the other Mac will list it.
    pub this_mac: String,
    /// Which Mac this is, said only once the other Mac has let it in.
    pub this_id: Option<String>,
    /// Where this Mac is on the tailnet, said with it.
    pub this_host: Option<String>,
    pub token: Option<String>,
    pub code: Option<String>,
}

impl Greeting {
    /// What to say first: the token when there is one, else ask to be let in.
    pub fn opening(&self) -> Vec<Step> {
        match &self.token {
            Some(token) => vec![Step::Send(FromPhone::Hello { token: token.clone() })],
            None => self.ask(),
        }
    }

    fn ask(&self) -> Vec<Step> {
        vec![
            Step::Send(FromPhone::Pair { name: self.this_mac.clone(), code: self.code.clone(), kind: DeviceKind::Mac }),
            // With a code it's let in at once; without one, someone over there has to click Allow.
            Step::Stand(if self.code.is_some() { Standing::Connecting } else { Standing::Asking }),
        ]
    }

    pub fn heard(&mut self, message: &FromMac) -> Vec<Step> {
        match message {
            FromMac::Paired { token } => {
                self.token = Some(token.clone());
                // A code works once.
                self.code = None;
                vec![Step::Keep(token.clone())]
            }
            FromMac::Welcome { mac, machine, exact, move_group, delivery } => {
                let mut steps = vec![
                    Step::Welcomed {
                        name: mac.clone(),
                        machine: machine.clone(),
                        exact: *exact,
                        move_group: *move_group,
                        delivery: *delivery,
                    },
                    Step::Stand(Standing::Linked),
                ];
                let host = self.this_host.clone();
                steps.extend(self.this_id.clone().map(|id| Step::Send(FromPhone::Machine { id, host })));
                steps.push(Step::Send(FromPhone::Stats { watch: true }));
                steps.push(Step::Send(FromPhone::Usage { watch: true }));
                steps
            }
            FromMac::Refused => vec![Step::Stand(Standing::Refused)],
            // Removed over there. It asks again only when the person here says so: asking by itself
            // would put the question back up on the Mac that just said no.
            FromMac::Unpaired => {
                self.token = None;
                vec![Step::Forget, Step::Stand(Standing::Refused)]
            }
            _ => Vec::new(),
        }
    }
}

/// Where copy and paste could go in the panes of one Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panes<T> {
    /// The one whose terminal has the keyboard.
    pub with_keyboard: Option<T>,
    /// The one in front: what gets the keyboard back when nothing else has it.
    pub in_front: Option<T>,
}

/// The terminal copy and paste are for: the one with the keyboard, or the one in front while nothing
/// else has it. While a linked Mac's repo shows, only its panes count: this Mac's are hidden then,
/// and what's pasted must never land in one. `None` when a text field has the keyboard, which gets
/// them instead.
pub fn terminal_for_keys<T>(here: Panes<T>, linked: Option<Panes<T>>, field_has_keys: bool) -> Option<T> {
    let showing = linked.unwrap_or(here);
    showing.with_keyboard.or(if field_has_keys { None } else { showing.in_front })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_and_paste_go_to_the_terminal_that_shows() {
        let panes = |with_keyboard, in_front| Panes { with_keyboard, in_front };
        let here = || panes(None, Some("here"));
        assert_eq!(terminal_for_keys(panes(Some("here"), Some("here")), None, true), Some("here"));
        assert_eq!(terminal_for_keys(here(), None, false), Some("here"), "after a dialog closes");
        assert_eq!(terminal_for_keys(here(), None, true), None, "a text field has it");
        // A linked Mac's repo shows: this Mac's pane in front is hidden behind it.
        let there = Some("there");
        assert_eq!(terminal_for_keys(here(), Some(panes(there, there)), true), there);
        assert_eq!(terminal_for_keys(here(), Some(panes(None, there)), false), there);
        assert_eq!(terminal_for_keys(here(), Some(panes(None, there)), true), None, "a field there has it");
        assert_eq!(terminal_for_keys(here(), Some(panes(None, None)), false), None, "never the hidden one");
    }

    #[test]
    fn reads_the_link_settings_shows() {
        let link = crate::phone::add::link("akyba-studio.acme.ts.net", 7377, "Sam's Studio", "ABCDEFGHIJKLMNOP");
        assert_eq!(
            Invitation::read(&link),
            Some(Invitation {
                host: "akyba-studio.acme.ts.net".into(),
                port: 7377,
                name: "Sam's Studio".into(),
                code: Some("ABCDEFGHIJKLMNOP".into()),
            })
        );
        assert_eq!(
            Invitation::read("akyba://add?host=studio").map(|invitation| (invitation.name, invitation.port)),
            Some(("studio".into(), 7377))
        );
        assert_eq!(Invitation::read("https://example.com"), None);
        assert_eq!(Invitation::read("akyba://add?name=x"), None);
        assert_eq!(Invitation::read("akyba://add?host=%zz"), None);
    }

    #[test]
    fn says_hello_with_a_token_and_asks_without() {
        let mut greeting =
            Greeting { this_mac: "Laptop".into(), this_id: None, this_host: None, token: None, code: None };
        assert_eq!(
            greeting.opening(),
            [
                Step::Send(FromPhone::Pair { name: "Laptop".into(), code: None, kind: DeviceKind::Mac }),
                Step::Stand(Standing::Asking),
            ]
        );
        assert_eq!(greeting.heard(&FromMac::Paired { token: "t1".into() }), [Step::Keep("t1".into())]);
        assert_eq!(greeting.opening(), [Step::Send(FromPhone::Hello { token: "t1".into() })]);
        let welcomed = greeting.heard(&FromMac::Welcome {
            mac: "Studio".into(),
            machine: None,
            exact: false,
            move_group: false,
            delivery: false,
        });
        assert!(welcomed.contains(&Step::Stand(Standing::Linked)));
        assert!(welcomed.contains(&Step::Send(FromPhone::Stats { watch: true })));
        assert!(welcomed.contains(&Step::Send(FromPhone::Usage { watch: true })));
        // Which Mac this is goes only to one that let it in, so not with the asking.
        let (id, host) = ("a1b2c3d4e5f60718".to_owned(), Some("akyba-laptop.acme.ts.net".to_owned()));
        (greeting.this_id, greeting.this_host) = (Some(id.clone()), host.clone());
        let says = Step::Send(FromPhone::Machine { id, host });
        assert!(!greeting.opening().contains(&says));
        assert!(
            greeting
                .heard(&FromMac::Welcome {
                    mac: "Studio".into(),
                    machine: None,
                    exact: false,
                    move_group: false,
                    delivery: false
                })
                .contains(&says)
        );
    }

    #[test]
    fn stops_once_removed_there_or_refused() {
        let mut greeting = Greeting {
            this_mac: "Laptop".into(),
            this_id: None,
            this_host: None,
            token: Some("old".into()),
            code: None,
        };
        assert_eq!(greeting.heard(&FromMac::Unpaired), [Step::Forget, Step::Stand(Standing::Refused)]);
        assert_eq!(greeting.token, None);
        assert_eq!(greeting.heard(&FromMac::Refused), [Step::Stand(Standing::Refused)]);
    }

    #[test]
    fn a_code_lets_in_once() {
        let mut greeting = Greeting {
            this_mac: "Laptop".into(),
            this_id: None,
            this_host: None,
            token: None,
            code: Some("CODE".into()),
        };
        assert!(greeting.opening().contains(&Step::Stand(Standing::Connecting)));
        greeting.heard(&FromMac::Paired { token: "t".into() });
        assert_eq!(greeting.code, None);
    }
}
