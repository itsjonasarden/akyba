//! Which phones may use Akyba. A phone asks once; the person at the Mac allows it; the phone gets
//! a token of its own and shows it every time it connects. Akyba keeps only each token's hash, so
//! the file of paired phones can't be used to connect if it's read.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The longest device name kept; a longer one is cut.
const MAX_NAME: usize = 60;

/// A phone allowed to use Akyba.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Akyba's own id for it, to remove it by.
    pub id: String,
    /// What the phone calls itself (`Sam's iPhone`), as it said when it asked.
    pub name: String,
    /// When it was allowed, in Unix seconds.
    pub paired_at: i64,
    /// The SHA-256 of its token, in hex.
    token_hash: String,
    /// Where its pushes go, once it registered for them.
    #[serde(default)]
    pub push: crate::phone::push::Targets,
    /// A phone, or another Mac's Akyba linked to this one.
    #[serde(default)]
    pub kind: DeviceKind,
    /// When it was last connected, in Unix seconds. Left out by an Akyba before 0.7, which also
    /// passes over this and the next one when it reads the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_here: Option<i64>,
    /// Which Mac it is, as it said once it was allowed: the id the same Mac gives in `welcome`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// Where that Mac is on the tailnet, as it said with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// What kind of device is paired: a phone, or a Mac whose Akyba links to this one (Machines).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    #[default]
    Phone,
    Mac,
}

/// Every phone allowed, as kept in the data folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Devices {
    pub devices: Vec<Device>,
}

impl Devices {
    /// Allows a phone: returns the token to give it, which is shown nowhere else.
    pub fn allow(&mut self, name: &str, kind: DeviceKind, now: i64) -> Option<String> {
        let token = random_hex(32)?;
        let id = random_hex(8)?;
        self.devices.push(Device {
            id,
            name: clean_name(name),
            paired_at: now,
            token_hash: hash(&token),
            push: crate::phone::push::Targets::default(),
            kind,
            last_here: None,
            machine: None,
            host: None,
        });
        Some(token)
    }

    /// The phone a token belongs to.
    pub fn with_token(&self, token: &str) -> Option<&Device> {
        let hashed = hash(token);
        self.devices.iter().find(|device| same(&device.token_hash, &hashed))
    }

    /// The phone with this id, to change.
    pub fn device_mut(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|device| device.id == id)
    }

    /// Forgets a phone; true if there was one. Its token works no more.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != id);
        self.devices.len() != before
    }
}

/// A name fit to show: one line, no control characters, not too long, never empty.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { "A phone".to_owned() } else { cleaned.to_owned() }
}

fn hash(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// Compares two hashes in the same time whatever they hold.
fn same(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

/// `bytes` random bytes from the system's generator, in hex; `None` if it can't give any.
/// How long a pairing code works, in seconds.
pub const CODE_LIFETIME: i64 = 10 * 60;

/// The code Settings → Devices shows (in its QR code), so a phone that has it is allowed without
/// anyone clicking Allow. Kept in memory only, good for ten minutes and for one phone.
#[derive(Debug, Default)]
pub struct PairingCode {
    current: Option<(String, i64)>,
}

impl PairingCode {
    /// The code to show now: the one made earlier while it still works, else a new one.
    pub fn current(&mut self, now: i64) -> Option<&str> {
        if self.current.as_ref().is_none_or(|(_, made)| now - made >= CODE_LIFETIME) {
            self.current = random_base32(10).map(|code| (code, now));
        }
        self.current.as_ref().map(|(code, _)| code.as_str())
    }

    /// Drops the code made last once it has expired; true when it did, so a QR code showing it is
    /// drawn again, once.
    pub fn expire(&mut self, now: i64) -> bool {
        self.current.take_if(|(_, made)| now - *made >= CODE_LIFETIME).is_some()
    }

    /// Whether `given` is the code and still works. A match uses it up, so the next phone needs
    /// the next one; a wrong code changes nothing.
    pub fn redeem(&mut self, given: &str, now: i64) -> bool {
        let good = self
            .current
            .as_ref()
            .is_some_and(|(code, made)| now - made < CODE_LIFETIME && same(&hash(code), &hash(given.trim())));
        if good {
            self.current = None;
        }
        good
    }
}

/// `bytes` random bytes in base32 (RFC 4648, no padding): 8 characters per 5 bytes, easy to
/// read aloud and safe in a URL.
fn random_base32(bytes: usize) -> Option<String> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut buffer = vec![0; bytes];
    getrandom::fill(&mut buffer).ok()?;
    let (mut bits, mut held, mut out) = (0_u32, 0_u32, String::new());
    for byte in buffer {
        bits = (bits << 8) | u32::from(byte);
        held += 8;
        while held >= 5 {
            held -= 5;
            out.push(char::from(ALPHABET[((bits >> held) & 31) as usize]));
        }
    }
    if held > 0 {
        out.push(char::from(ALPHABET[((bits << (5 - held)) & 31) as usize]));
    }
    Some(out)
}

pub fn random_hex(bytes: usize) -> Option<String> {
    let mut buffer = vec![0; bytes];
    getrandom::fill(&mut buffer).ok()?;
    Some(to_hex(&buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_code_works_once_and_for_ten_minutes() {
        let mut codes = PairingCode::default();
        let code = codes.current(1_000).expect("a code").to_owned();
        assert_eq!(code.len(), 16);
        assert!(code.chars().all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c)));
        assert_eq!(codes.current(1_100), Some(code.as_str()), "the same code while it works");
        assert!(!codes.redeem("WRONGCODEWRONG22", 1_100));
        assert!(codes.redeem(&code, 1_100), "a wrong guess doesn't spend it");
        assert!(!codes.redeem(&code, 1_101), "used once");
        let next = codes.current(1_101).expect("a new code").to_owned();
        assert_ne!(next, code);
        assert!(!codes.redeem(&next, 1_101 + CODE_LIFETIME), "expired");
        assert!(!codes.expire(1_100 + CODE_LIFETIME), "still works");
        assert!(codes.expire(1_101 + CODE_LIFETIME));
        assert!(!codes.expire(1_102 + CODE_LIFETIME), "said once, however long nobody makes another");
        assert_ne!(codes.current(1_101 + CODE_LIFETIME), Some(next.as_str()), "made again once expired");
    }

    #[test]
    fn an_allowed_phone_connects_with_its_token_until_removed() {
        let mut devices = Devices::default();
        let token = devices.allow("Sam's iPhone", DeviceKind::Phone, 1_700_000_000).expect("a token");
        assert_eq!(token.len(), 64);
        let device = devices.with_token(&token).expect("the phone").clone();
        assert_eq!(device.name, "Sam's iPhone");
        assert_eq!(devices.with_token("not the token"), None);
        assert_eq!(devices.with_token(""), None);
        assert!(devices.remove(&device.id));
        assert_eq!(devices.with_token(&token), None);
        assert!(!devices.remove(&device.id));
    }

    #[test]
    fn files_go_between_this_akyba_and_an_older_one() {
        // As 0.6 wrote it, and as it reads what this one writes: unknown fields pass, an unknown
        // kind wouldn't, so the kinds stay the two it knows.
        let older = r#"{"devices":[{"id":"1","name":"Sam's iPad","paired_at":5,"token_hash":"ab","kind":"phone"}]}"#;
        let mut devices: Devices = serde_json::from_str(older).expect("reads an older file");
        assert_eq!((devices.devices[0].last_here, devices.devices[0].machine.clone()), (None, None));
        assert_eq!(serde_json::to_value(&devices).expect("writes")["devices"][0].get("last_here"), None);
        let ipad = devices.device_mut("1").expect("the iPad");
        (ipad.last_here, ipad.machine) = (Some(9), Some("a1b2c3d4e5f60718".into()));
        ipad.host = Some("akyba-studio.acme.ts.net".into());
        let written = serde_json::to_value(&devices).expect("writes");
        assert_eq!(written["devices"][0]["kind"], "phone");
        assert_eq!(written["devices"][0]["token_hash"], "ab");
    }

    #[test]
    fn keeps_only_the_tokens_hash() {
        let mut devices = Devices::default();
        let token = devices.allow("phone", DeviceKind::Phone, 0).expect("a token");
        let saved = serde_json::to_string(&devices).expect("serialises");
        assert!(!saved.contains(&token));
        let loaded: Devices = serde_json::from_str(&saved).expect("loads");
        assert!(loaded.with_token(&token).is_some());
    }

    #[test]
    fn each_phone_gets_its_own_token() {
        let mut devices = Devices::default();
        let one = devices.allow("one", DeviceKind::Phone, 0).expect("a token");
        let two = devices.allow("two", DeviceKind::Phone, 0).expect("a token");
        assert_ne!(one, two);
        assert_eq!(devices.with_token(&two).map(|device| device.name.as_str()), Some("two"));
    }

    #[test]
    fn cleans_names_for_showing() {
        assert_eq!(clean_name("  Sam's iPhone \n"), "Sam's iPhone");
        assert_eq!(clean_name("evil\u{1b}[2Jname"), "evil[2Jname");
        assert_eq!(clean_name(""), "A phone");
        assert_eq!(clean_name(&"x".repeat(500)).len(), MAX_NAME);
    }
}
