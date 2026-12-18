//! Settings → Devices: this Mac's way to the person's other devices, as one page. Here is what the
//! page holds and what it says, from what the app knows: whether this Mac is connected, the Macs
//! found to add, who asks to be let in, and every device linked or allowed, each once.

use crate::agents::state::AgentState;
use crate::phone::pairing::DeviceKind;

/// What a device is, for its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Phone,
    Tablet,
    Mac,
}

impl Kind {
    /// A phone and an iPad ask the same way, so an iPad is told by the name it gives.
    pub fn of(kind: DeviceKind, name: &str) -> Self {
        match kind {
            DeviceKind::Mac => Self::Mac,
            DeviceKind::Phone if name.to_lowercase().contains("ipad") => Self::Tablet,
            DeviceKind::Phone => Self::Phone,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Phone => "smartphone",
            Self::Tablet => "tablet",
            Self::Mac => "monitor",
        }
    }
}

/// Whether this Mac is connected to the person's account, where its devices meet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// Never connected: one button does it all.
    New,
    /// On its way, and what it waits for.
    Connecting(Wait),
    /// Connected, signed in as this account when it's known.
    On { account: Option<String> },
    /// Connected before, switched on, and the sign-in has run out or was ended elsewhere.
    SignedOut,
    /// Connected before and switched off.
    Off,
    /// The account's network takes only devices that send Tailscale their logs, and Akyba's doesn't.
    WantsLogs,
    /// Switched on, but nothing can reach this Mac: why.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// For Tailscale to start.
    Start,
    /// Still that, longer than it ever takes on a Mac that's online.
    Slow,
    /// For the person to sign in, in their browser.
    SignIn,
    /// For their tailnet's admin to let this Mac on it.
    Approval,
    /// For Tailscale to hear that this Mac signs out.
    SignOut,
}

impl Connection {
    pub fn words(&self) -> String {
        match self {
            Self::New => "See this Mac's agents on your iPhone, iPad and other Macs, and answer them from there. \
                          Connect opens your browser to sign in to Tailscale."
                .into(),
            Self::Connecting(Wait::Start) => "Starting Tailscale…".into(),
            Self::Connecting(Wait::Slow) => "Tailscale is taking long to start. Check that this Mac is online.".into(),
            Self::Connecting(Wait::Approval) => {
                "Signed in. An admin of your Tailscale network has to approve this Mac first.".into()
            }
            Self::Connecting(Wait::SignOut) => "Signing out of Tailscale…".into(),
            Self::Connecting(Wait::SignIn) => "Waiting for you to sign in to Tailscale in your browser.".into(),
            Self::On { account: Some(account) } => {
                format!("Signed in as {account}. Use the same account on every device.")
            }
            Self::On { account: None } => "Use the same account on every device.".into(),
            Self::SignedOut => "Signed out of Tailscale, so your devices can't connect. \
                                Connect opens your browser to sign in again."
                .into(),
            Self::Off => "Off. Your devices can't reach this Mac, and it can't reach your other Macs.".into(),
            Self::WantsLogs => "This account's network only takes devices that send Tailscale their logs, and \
                                Akyba's stay on this Mac. Sign out to use another account."
                .into(),
            Self::Failed(why) => format!("Your devices can't connect right now: {why}."),
        }
    }
}

/// Another Mac that runs Akyba and isn't linked yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub ask: Ask,
    /// The link being made, once Add was pressed.
    pub key: Option<u64>,
}

/// Where asking another Mac to let this one in stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Not,
    Waiting,
    Refused,
    Away(String),
}

impl Found {
    pub fn words(&self) -> String {
        match &self.ask {
            Ask::Not => "Add it to see its agents here. Press Allow there once.".into(),
            Ask::Waiting => format!("Waiting for you to press Allow in Akyba on {}.", self.name),
            Ask::Refused => "It doesn't allow this Mac.".into(),
            Ask::Away(why) => format!("Away. {why}"),
        }
    }
}

/// A device asking to be let in here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    /// Its connection, so an answer is for this request and no other.
    pub client: u64,
    pub name: String,
    pub kind: Kind,
    /// How long ago it asked, in seconds.
    pub ago: i64,
}

impl Asking {
    pub fn words(&self) -> String {
        format!("Asked {}.", ago(self.ago))
    }
}

/// What the question about letting a device in says. The name is the device's own word and could
/// be anyone's, so it's quoted as that; what kind of device it is comes first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub words: String,
    /// The notification's line, while Akyba is in the background.
    pub notice: String,
}

impl Question {
    pub fn about(name: &str, kind: DeviceKind) -> Self {
        let (title, device) = match kind {
            DeviceKind::Mac => ("Allow this Mac?", "A Mac"),
            DeviceKind::Phone => ("Allow this iPhone or iPad?", "An iPhone or iPad"),
        };
        Self {
            title,
            words: format!(
                "{device} that calls itself \"{name}\" wants to connect. It will see every terminal open in Akyba and \
                 can type in them. Allow it only if it's yours and you're connecting it now."
            ),
            notice: format!("{device} that calls itself \"{name}\" wants to connect"),
        }
    }
}

/// A device that's linked from here, allowed in here, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    pub state: State,
    /// The link to it, when this Mac shows its agents.
    pub linked: Option<u64>,
    /// Its ids among the devices allowed in here.
    pub allowed: Vec<String>,
    /// Which Mac it is, once it said.
    pub machine: Option<String>,
    /// Where it is on the tailnet, once it said.
    pub host: Option<String>,
    /// The same Mac among those found, when it's allowed in and its agents don't show here yet.
    pub found: Option<Found>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Here now, with what its agents do when it's a Mac linked from here.
    Connected {
        working: usize,
        need_you: usize,
    },
    Connecting,
    /// Not reachable, and why.
    Away(String),
    /// Seconds since it was last here.
    LastHere(i64),
    /// Seconds since it was allowed, for one not seen since Akyba started keeping that.
    Allowed(i64),
}

impl State {
    /// A linked Mac that's here, from its agents' states.
    pub fn connected(agents: impl IntoIterator<Item = AgentState>) -> Self {
        let (mut working, mut need_you) = (0, 0);
        for agent in agents {
            match agent {
                AgentState::Working => working += 1,
                AgentState::NeedsYou | AgentState::Error => need_you += 1,
                AgentState::Shell | AgentState::Idle | AgentState::YourTurn => {}
            }
        }
        Self::Connected { working, need_you }
    }

    pub fn words(&self) -> String {
        let agents = |count: usize| if count == 1 { "1 agent".to_owned() } else { format!("{count} agents") };
        let need = |count: usize| if count == 1 { "needs" } else { "need" };
        match self {
            Self::Connected { working: 0, need_you: 0 } => "Connected.".into(),
            Self::Connected { working, need_you: 0 } => format!("Connected. {} working.", agents(*working)),
            Self::Connected { working: 0, need_you } => {
                format!("Connected. {} {} you.", agents(*need_you), need(*need_you))
            }
            Self::Connected { working, need_you } => {
                format!("Connected. {} working, {need_you} {} you.", agents(*working), need(*need_you))
            }
            Self::Connecting => "Connecting…".into(),
            Self::Away(why) => format!("Away. {why}"),
            Self::LastHere(seconds) => format!("Last here {}.", ago(*seconds)),
            Self::Allowed(seconds) => format!("Allowed {}.", ago(*seconds)),
        }
    }
}

impl Device {
    /// Its line: where it stands, or for one found too what adding it gives, then how that goes.
    pub fn words(&self) -> String {
        match &self.found {
            Some(Found { ask: Ask::Not, .. }) => "Allowed here. Add it to see its agents too.".into(),
            Some(found) => found.words(),
            None => self.state.words(),
        }
    }

    /// What Remove's question says goes: what shows here, what the device can do here, or both.
    pub fn cost(&self) -> String {
        let name = &self.name;
        match (self.linked.is_some(), self.allowed.is_empty()) {
            (true, false) => format!(
                "Its repositories and agents leave this Mac, and {name} stops seeing this Mac's. \
                 To connect them again, add {name} again."
            ),
            (true, true) => {
                format!("Its repositories and agents leave this Mac. To connect again, add {name} again.")
            }
            (false, _) => {
                format!("{name} stops seeing this Mac's agents at once. It can ask again.")
            }
        }
    }
}

/// Everything the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub connection: Connection,
    /// The name Tailscale still lists this Mac by, after a sign-out it couldn't be told of.
    pub left_behind: Option<String>,
    pub found: Vec<Found>,
    pub asking: Vec<Asking>,
    pub devices: Vec<Device>,
}

impl Page {
    /// Whether devices can be added now: only this Mac connected can show a code or a link.
    pub fn can_add(&self) -> bool {
        matches!(self.connection, Connection::On { .. })
    }

    /// How to add another Mac: in full until there's one, then in short.
    pub fn another_mac(&self) -> &'static str {
        if self.devices.iter().any(|device| device.kind == Kind::Mac) {
            "Press Connect in Settings → Devices there."
        } else {
            "Open Settings → Devices in Akyba there and press Connect. It shows up here by itself. \
             Or paste this Mac's link there."
        }
    }
}

/// A Mac's name from where it is on the tailnet, for one that never said it: Akyba names its nodes
/// "akyba-" and the Mac's name with its punctuation lost, so `akyba-sam-s-studio.acme.ts.net` reads
/// "Sam's Studio". The iPhone app reads them the same way.
pub fn name_from_host(host: &str) -> String {
    let label = host.split('.').next().unwrap_or(host);
    let mut words: Vec<String> = Vec::new();
    for word in label.strip_prefix("akyba-").unwrap_or(label).split('-').filter(|word| !word.is_empty()) {
        match (word, words.last_mut()) {
            ("s", Some(last)) => last.push_str("'s"),
            ("macbook", _) => words.push("MacBook".into()),
            ("imac", _) => words.push("iMac".into()),
            ("mini", Some(last)) if last == "Mac" => words.push("mini".into()),
            _ => words.push(word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect()),
        }
    }
    if words.is_empty() { "Mac".into() } else { words.join(" ") }
}

/// The Macs to offer, each once, by name: those of the person's own on the tailnet (`own`, where
/// each is) that answered as Akyba (`answered`) or say so on the local network (`nearby`, a name
/// and where it is), without this Mac and those linked. The local network only adds to what's
/// known of a Mac: anyone there can claim anything, so one that isn't the person's own stays out.
pub fn to_add(
    own: &[String],
    answered: &[String],
    nearby: &[(String, String)],
    this_mac: &str,
    linked: &[String],
) -> Vec<(String, String)> {
    let same = same_host;
    let mut found: Vec<(String, String)> = Vec::new();
    for host in own {
        if same(host, this_mac) || linked.iter().any(|linked| same(linked, host)) {
            continue;
        }
        let said =
            nearby.iter().find(|(_, at)| same(at, host)).map(|(name, _)| crate::phone::pairing::clean_name(name));
        if (said.is_some() || answered.iter().any(|answered| same(answered, host)))
            && !found.iter().any(|(_, known)| same(known, host))
        {
            found.push((said.unwrap_or_else(|| name_from_host(host)), host.clone()));
        }
    }
    found.sort();
    found
}

/// What signing out costs, for its question.
pub const SIGN_OUT_COST: &str = "Your devices can't reach this Mac, and it can't reach your other Macs, until you \
                                 connect again. They stay on this page, and reach it again on the same account.";

/// How to finish a sign-out Tailscale couldn't be told of, by hand.
pub fn left_behind(name: &str) -> String {
    format!(
        "Tailscale couldn't be reached to tell it. To finish, remove {name} there: \
         Machines, the ⋯ beside it, Remove."
    )
}

/// The linked Macs and the devices allowed in, one row each: a Mac that's both is one row, its
/// state the link's, which knows more. Only a Mac's own id says two are the same; a shared name
/// doesn't (two can both be called Studio), and Remove would then take the wrong one with it. A Mac
/// that hasn't said its id, its Akyba being older than 0.7, keeps two rows.
///
/// One allowed in that's also among those `found` takes that row into its own, known by where it said
/// it is. What isn't allowed in said nothing, and stays as it was found.
pub fn merge(linked: Vec<Device>, allowed: Vec<Device>, found: &mut Vec<Found>) -> Vec<Device> {
    let mut rows = linked;
    for device in allowed {
        let same = rows.iter_mut().find(|row| {
            [row.kind, device.kind] == [Kind::Mac; 2] && row.machine.is_some() && row.machine == device.machine
        });
        match same {
            Some(row) => {
                // Allowed twice, its first token lost: what it was let in with last is how it comes now.
                if row.linked.is_none() {
                    (row.state, row.host) = (device.state, device.host.or_else(|| row.host.take()));
                }
                row.allowed.extend(device.allowed);
            }
            None => rows.push(device),
        }
    }
    for row in rows.iter_mut().filter(|row| row.kind == Kind::Mac && row.linked.is_none()) {
        let at = row.host.as_ref().and_then(|host| found.iter().position(|found| same_host(&found.host, host)));
        row.found = at.map(|at| found.remove(at));
    }
    rows
}

/// Whether two names are one place on the tailnet.
fn same_host(one: &str, other: &str) -> bool {
    one.trim_end_matches('.').eq_ignore_ascii_case(other.trim_end_matches('.'))
}

/// Whether `host` can be a place on a tailnet: a device says its own, so it's looked at before it's
/// kept.
pub fn is_host(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').count() > 1
        && host.trim_end_matches('.').split('.').all(|label| {
            (1..=63).contains(&label.len()) && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// How long ago, in words: "just now", "2 minutes ago", "3 days ago".
pub fn ago(seconds: i64) -> String {
    let count = |number: i64, unit: &str| {
        if number == 1 { format!("1 {unit} ago") } else { format!("{number} {unit}s ago") }
    };
    match seconds {
        ..60 => "just now".into(),
        60..3_600 => count(seconds / 60, "minute"),
        3_600..86_400 => count(seconds / 3_600, "hour"),
        86_400..1_209_600 => count(seconds / 86_400, "day"),
        1_209_600..5_184_000 => count(seconds / 604_800, "week"),
        _ => count(seconds / 2_592_000, "month"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, kind: Kind, linked: Option<u64>, allowed: &[&str]) -> Device {
        Device {
            name: name.into(),
            kind,
            state: State::connected([]),
            linked,
            allowed: allowed.iter().map(|id| (*id).to_owned()).collect(),
            machine: None,
            host: None,
            found: None,
        }
    }

    fn mac(id: &str, linked: Option<u64>, allowed: &[&str]) -> Device {
        Device { machine: Some(id.into()), ..device("MacBook Pro", Kind::Mac, linked, allowed) }
    }

    #[test]
    fn an_ipad_is_told_by_its_name() {
        assert_eq!(Kind::of(DeviceKind::Phone, "Sam's iPhone"), Kind::Phone);
        assert_eq!(Kind::of(DeviceKind::Phone, "Sam's iPad"), Kind::Tablet);
        assert_eq!(Kind::of(DeviceKind::Mac, "Studio"), Kind::Mac);
    }

    #[test]
    fn a_mac_linked_and_allowed_is_one_row() {
        let phone = device("Sam's iPhone", Kind::Phone, None, &["c"]);
        // Allowed twice, the token of the first time forgotten: still the one Mac.
        let rows = merge(
            vec![mac("one", Some(1), &[])],
            vec![mac("one", None, &["a"]), mac("one", None, &["b"]), phone],
            &mut vec![],
        );
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].linked, rows[0].allowed.join(" ")), (Some(1), "a b".into()));
        assert!(rows[0].cost().contains("stops seeing this Mac's"));
    }

    #[test]
    fn macs_are_never_taken_for_one_by_their_name() {
        let twice = Device { state: State::LastHere(90), ..mac("one", None, &["a"]) };
        let rows = merge(Vec::new(), vec![twice, mac("one", None, &["b"])], &mut vec![]);
        assert_eq!((rows.len(), rows[0].words()), (1, "Connected.".into()), "not linked, allowed twice");
        let rows = merge(vec![mac("one", Some(1), &[])], vec![mac("two", None, &["a"])], &mut vec![]);
        assert_eq!(rows.len(), 2, "two Macs of one name");
        let unsaid = || device("MacBook Pro", Kind::Mac, None, &["a"]);
        assert_eq!(
            merge(vec![mac("one", Some(1), &[])], vec![unsaid()], &mut vec![]).len(),
            2,
            "one didn't say which it is"
        );
        assert_eq!(merge(vec![device("MacBook Pro", Kind::Mac, Some(1), &[])], vec![unsaid()], &mut vec![]).len(), 2);
        let phone = Device { kind: Kind::Phone, ..mac("one", None, &["a"]) };
        assert_eq!(merge(vec![mac("one", Some(1), &[])], vec![phone], &mut vec![]).len(), 2, "a phone is no Mac");
    }

    #[test]
    fn a_mac_allowed_in_and_found_is_one_row() {
        let found = |name: &str, ask: Ask| Found {
            name: name.into(),
            host: format!("akyba-{name}.acme.ts.net"),
            port: 7377,
            ask,
            key: None,
        };
        let at = |host: &str| Device { host: Some(format!("akyba-{host}.acme.ts.net.")), ..mac("one", None, &["a"]) };
        let mut others = vec![found("studio", Ask::Not), found("attic", Ask::Not)];
        let rows = merge(Vec::new(), vec![at("studio")], &mut others);
        assert_eq!((rows.len(), others.len()), (1, 1), "found once, in its own row");
        assert_eq!(rows[0].words(), "Allowed here. Add it to see its agents too.");
        assert_eq!(others[0].name, "attic");
        // While it's being added, the row says how that goes.
        let rows = merge(Vec::new(), vec![at("studio")], &mut vec![found("studio", Ask::Waiting)]);
        assert_eq!(rows[0].words(), "Waiting for you to press Allow in Akyba on studio.");
        // One that never said where it is, an older Akyba, isn't guessed at; nor is a phone that says so.
        let phone = Device { kind: Kind::Phone, ..at("studio") };
        for said in [mac("one", None, &["a"]), phone, at("desk")] {
            let mut others = vec![found("studio", Ask::Not)];
            let rows = merge(Vec::new(), vec![said], &mut others);
            assert_eq!((rows[0].found.is_none(), others.len()), (true, 1));
            assert_eq!(rows[0].words(), "Connected.");
        }
    }

    #[test]
    fn a_place_on_a_tailnet_looks_like_one() {
        assert!(is_host("akyba-studio.acme.ts.net") && is_host("akyba-studio.acme.ts.net."));
        for said in ["", "studio", "a b.ts.net", "akyba..net", "akyba/x.ts.net", &format!("{}.net", "a".repeat(64))] {
            assert!(!is_host(said), "{said}");
        }
    }

    #[test]
    fn says_what_a_macs_agents_do() {
        use AgentState::{Idle, NeedsYou, Shell, Working};
        assert_eq!(State::connected([Shell, Idle]).words(), "Connected.");
        assert_eq!(State::connected([Working]).words(), "Connected. 1 agent working.");
        assert_eq!(State::connected([Working, Working, Working]).words(), "Connected. 3 agents working.");
        assert_eq!(State::connected([NeedsYou]).words(), "Connected. 1 agent needs you.");
        assert_eq!(State::connected([Working, NeedsYou, NeedsYou]).words(), "Connected. 1 agent working, 2 need you.");
    }

    #[test]
    fn reads_a_macs_name_from_where_it_is() {
        assert_eq!(name_from_host("akyba-sam-s-macbook-pro.acme.ts.net"), "Sam's MacBook Pro");
        assert_eq!(name_from_host("akyba-studio-1.acme.ts.net."), "Studio 1");
        assert_eq!(name_from_host("akyba-mac-mini.acme.ts.net"), "Mac mini");
        assert_eq!(name_from_host("akyba.acme.ts.net"), "Akyba");
        assert_eq!(name_from_host(""), "Mac");
    }

    #[test]
    fn offers_each_of_the_persons_macs_once() {
        let hosts =
            |names: &[&str]| -> Vec<String> { names.iter().map(|name| format!("akyba-{name}.acme.ts.net")).collect() };
        let nearby = |name: &str, host: &str| (name.to_owned(), format!("akyba-{host}.acme.ts.net."));
        let own = hosts(&["attic", "laptop", "mini", "studio", "studio", "desk"]);
        let found = to_add(
            &own,
            &hosts(&["laptop", "mini", "studio"]),
            // Studio says its own name; a stranger's Mac on the same Wi-Fi isn't the person's.
            &[nearby("Sam's Studio", "studio"), nearby("Kim's MacBook", "kims"), nearby("Desk", "desk")],
            "akyba-laptop.acme.ts.net",
            &hosts(&["mini"]),
        );
        let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
        // Attic never answered, laptop is this Mac, mini is linked.
        assert_eq!(names, ["Desk", "Sam's Studio"]);
        assert_eq!(to_add(&own, &hosts(&["attic"]), &[], "", &[]), [("Attic".to_owned(), own[0].clone())]);
    }

    #[test]
    fn the_question_says_whose_word_the_name_is() {
        let mac = Question::about("Sam's iPhone", DeviceKind::Mac);
        assert_eq!(mac.title, "Allow this Mac?");
        assert!(mac.words.starts_with("A Mac that calls itself \"Sam's iPhone\" wants to connect."));
        let phone = Question::about("Sam's iPad", DeviceKind::Phone);
        assert_eq!(phone.title, "Allow this iPhone or iPad?");
        assert_eq!(phone.notice, "An iPhone or iPad that calls itself \"Sam's iPad\" wants to connect");
    }

    #[test]
    fn says_how_long_ago() {
        assert_eq!(ago(-5), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(120), "2 minutes ago");
        assert_eq!(ago(7_200), "2 hours ago");
        assert_eq!(ago(86_400 * 3), "3 days ago");
        assert_eq!(ago(86_400 * 14), "2 weeks ago");
        assert_eq!(ago(86_400 * 60), "2 months ago");
    }

    #[test]
    fn says_how_to_add_a_mac_in_full_only_the_first_time() {
        let mut page = Page {
            connection: Connection::On { account: None },
            left_behind: None,
            found: Vec::new(),
            asking: Vec::new(),
            devices: vec![device("Sam's iPhone", Kind::Phone, None, &["a"])],
        };
        assert!(page.can_add() && page.another_mac().contains("paste this Mac's link"));
        page.devices.push(device("Studio", Kind::Mac, Some(1), &[]));
        assert!(!page.another_mac().contains("paste"));
        page.connection = Connection::Off;
        assert!(!page.can_add());
    }
}
