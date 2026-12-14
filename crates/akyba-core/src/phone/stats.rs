//! What a Mac says about itself to a phone or another Mac (Machines): which Mac it is, and how
//! busy it is (CPU, memory, network, disk) and how hot (macOS's thermal state). Exact
//! temperatures need an administrator, so they aren't here.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How often stats go out while they move, and while they don't.
pub const EVERY: Duration = Duration::from_secs(2);
pub const QUIET_EVERY: Duration = Duration::from_secs(10);

/// Which Mac this is, sent in `welcome`: its id tells two Macs of the same name apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// Random, made once and kept in the data folder.
    pub id: String,
    /// What it is, in Apple's words (`Mac mini`), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Its system (`macOS 26.1`), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
}

/// One look at the Mac. Each part is left out when it couldn't be read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// CPU in use across every core, in whole percent (0–100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu: Option<u8>,
    /// How many cores share that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cores: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<Disk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<Thermal>,
    /// Seconds since the Mac started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime: Option<u64>,
}

/// Memory in bytes: what's in use (as Activity Monitor's Memory Used), of the whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

/// Bytes a second, over every network interface but loopback, since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    #[serde(rename = "in")]
    pub received: u64,
    #[serde(rename = "out")]
    pub sent: u64,
}

/// The startup disk, in bytes: what's free (as Finder counts it, purgeable space included), of the
/// whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

/// macOS's thermal state (`NSProcessInfo.thermalState`): how hard the Mac is cooling, and from
/// `serious` on, slowing itself down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thermal {
    Nominal,
    Fair,
    Serious,
    Critical,
}

impl Thermal {
    /// From `NSProcessInfoThermalState`'s number (0 nominal … 3 critical).
    pub fn from_raw(raw: isize) -> Option<Self> {
        match raw {
            0 => Some(Self::Nominal),
            1 => Some(Self::Fair),
            2 => Some(Self::Serious),
            3 => Some(Self::Critical),
            _ => None,
        }
    }
}

/// Reads the Mac's stats, keeping what the next look compares against (CPU time, bytes sent).
/// Slow enough to belong on a background thread.
pub struct Sampler {
    system: sysinfo::System,
    networks: sysinfo::Networks,
    disks: sysinfo::Disks,
    /// When the network was last read, to turn bytes into bytes a second.
    last: Option<Instant>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        let mut system = sysinfo::System::new();
        // CPU use is the difference between two looks; the first one only sets the start.
        system.refresh_cpu_usage();
        Self {
            system,
            networks: sysinfo::Networks::new_with_refreshed_list(),
            disks: sysinfo::Disks::new_with_refreshed_list(),
            last: Some(Instant::now()),
        }
    }

    /// One look; `thermal` comes from the app, which asks macOS for it. Without `full`, only the
    /// CPU and heat a chip shows, which cost next to nothing to read; the rest only while a card,
    /// a phone or a linked Mac shows them.
    pub fn sample(&mut self, thermal: Option<Thermal>, full: bool) -> Stats {
        self.system.refresh_cpu_usage();
        let cpus = self.system.cpus().len();
        if !full {
            // The next full look has no rate to give: there's no recent count to compare with.
            self.last = None;
            return Stats {
                cpu: (cpus > 0).then(|| percent(self.system.global_cpu_usage())),
                cores: u16::try_from(cpus).ok().filter(|cores| *cores > 0),
                thermal,
                ..Stats::default()
            };
        }
        self.system.refresh_memory();
        self.networks.refresh();
        self.disks.refresh();
        let now = Instant::now();
        let seconds = self.last.map(|last| now.duration_since(last).as_secs_f64()).filter(|s| *s > 0.1);
        self.last = Some(now);
        let total = self.system.total_memory();
        let (received, sent) = self
            .networks
            .iter()
            .filter(|(name, _)| !name.starts_with("lo"))
            .fold((0, 0), |(received, sent), (_, data)| (received + data.received(), sent + data.transmitted()));
        // The startup disk; on APFS its free space is the whole container's, as Finder shows.
        let disk = self.disks.iter().find(|disk| disk.mount_point() == Path::new("/"));
        Stats {
            cpu: (cpus > 0).then(|| percent(self.system.global_cpu_usage())),
            cores: u16::try_from(cpus).ok().filter(|cores| *cores > 0),
            memory: (total > 0).then(|| Memory { used: self.system.used_memory(), total }),
            network: seconds
                .map(|seconds| Network { received: per_second(received, seconds), sent: per_second(sent, seconds) }),
            disk: disk.map(|disk| Disk { free: disk.available_space(), total: disk.total_space() }),
            thermal,
            uptime: Some(sysinfo::System::uptime()).filter(|uptime| *uptime > 0),
        }
    }
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0–100 first")]
fn percent(value: f32) -> u8 {
    value.round().clamp(0.0, 100.0) as u8
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "a rate, rounded"
)]
fn per_second(bytes: u64, seconds: f64) -> u64 {
    (bytes as f64 / seconds).round().max(0.0) as u64
}

/// Bytes as people read them, in the decimal units macOS uses: `12.4 GB`, `210 GB`, `1 TB`.
pub fn bytes(count: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[expect(clippy::cast_precision_loss, reason = "a size to read, not to count")]
    let mut value = count as f64;
    let mut unit = 0;
    while value >= 1000. && unit < UNITS.len() - 1 {
        value /= 1000.;
        unit += 1;
    }
    // One decimal below ten, and below a hundred unless it's whole: 12.4 GB, 210 GB, 1 TB.
    if value < 100. && (value - value.round()).abs() >= 0.05 && unit > 0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// A rate, as `182 KB/s`.
pub fn rate(per_second: u64) -> String {
    format!("{}/s", bytes(per_second))
}

/// How long a Mac has been up, in its largest whole unit: `3 hours`, `10 days`.
pub fn uptime(seconds: u64) -> String {
    let (count, unit) = match seconds {
        0..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

impl Thermal {
    /// In words, for the machine's card.
    pub fn words(self) -> &'static str {
        match self {
            Self::Nominal => "Normal",
            Self::Fair => "Warm",
            Self::Serious => "Hot, slowing down",
            Self::Critical => "Too hot, slowing down a lot",
        }
    }

    /// Whether the Mac slows itself down to cool: worth saying where the machine shows.
    pub fn throttled(self) -> bool {
        matches!(self, Self::Serious | Self::Critical)
    }
}

/// Made-up stats for spikes and screenshots (`AKYBA_FAKE_STATS=1`): a Mac mini at work.
pub fn fake(thermal: Option<Thermal>) -> Stats {
    Stats {
        cpu: Some(23),
        cores: Some(10),
        memory: Some(Memory { used: 12_400_000_000, total: 32_000_000_000 }),
        network: Some(Network { received: 182_000, sent: 40_000 }),
        disk: Some(Disk { free: 210_000_000_000, total: 1_000_000_000_000 }),
        thermal: thermal.or(Some(Thermal::Nominal)),
        uptime: Some(864_000),
    }
}

/// One row of a Mac's card, in words to show: CPU, Memory, Disk, Network, Heat, and whatever a
/// newer Mac reads. The Mac that read the stats words them, so a phone or an older Mac shows a
/// reading it has never heard of without learning it first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub label: String,
    /// A small aside after the label (`10 cores`, `210 GB free`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    pub value: String,
    /// How full, 0–100, for a reading drawn with a meter under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<f64>,
    #[serde(default, skip_serializing_if = "Level::is_normal")]
    pub level: Level,
}

/// How much a reading should be noticed: its value turns orange at `warn`, red at `alarm`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Normal,
    Warn,
    Alarm,
    /// A level a newer Mac knows and this one doesn't: shown as normal.
    #[serde(other)]
    Unknown,
}

impl Level {
    pub fn is_normal(&self) -> bool {
        matches!(self, Self::Normal | Self::Unknown)
    }
}

impl From<Thermal> for Level {
    fn from(thermal: Thermal) -> Self {
        match thermal {
            Thermal::Nominal | Thermal::Fair => Self::Normal,
            Thermal::Serious => Self::Warn,
            Thermal::Critical => Self::Alarm,
        }
    }
}

impl Reading {
    fn new(label: &str, detail: impl Into<String>, value: impl Into<String>) -> Self {
        Self { label: label.to_owned(), detail: detail.into(), value: value.into(), meter: None, level: Level::Normal }
    }

    fn metered(mut self, percent: f64) -> Self {
        // One decimal is finer than any meter draws, and keeps the message short.
        self.meter = Some((percent.clamp(0., 100.) * 10.).round() / 10.);
        self
    }
}

#[expect(clippy::cast_precision_loss, reason = "a share to draw")]
fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 { 0. } else { part as f64 / whole as f64 * 100. }
}

impl Stats {
    /// The card's rows, in the order it shows them; a part that wasn't read has no row.
    pub fn readings(&self) -> Vec<Reading> {
        let mut rows = Vec::new();
        if let Some(cpu) = self.cpu {
            let cores = self.cores.map(|cores| format!("{cores} cores")).unwrap_or_default();
            rows.push(Reading::new("CPU", cores, format!("{cpu}%")).metered(f64::from(cpu)));
        }
        if let Some(memory) = self.memory {
            let value = format!("{} of {}", bytes(memory.used), bytes(memory.total));
            rows.push(Reading::new("Memory", "", value).metered(share(memory.used, memory.total)));
        }
        if let Some(disk) = self.disk {
            let used = share(disk.total.saturating_sub(disk.free), disk.total);
            rows.push(Reading::new("Disk", format!("{} free", bytes(disk.free)), bytes(disk.total)).metered(used));
        }
        if let Some(network) = self.network {
            let value = format!("↓ {}   ↑ {}", rate(network.received), rate(network.sent));
            rows.push(Reading::new("Network", "", value));
        }
        if let Some(thermal) = self.thermal {
            rows.push(Reading { level: thermal.into(), ..Reading::new("Heat", "", thermal.words()) });
        }
        rows
    }

    /// The card's line under the name: what the Mac is and how long it's been up
    /// (`Mac mini · up 10 days`).
    pub fn about(&self, model: Option<&str>) -> String {
        [model.map(str::to_owned), self.uptime.map(|up| format!("up {}", uptime(up)))]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// The `stats` message: the readings as numbers, and the same in words for the card. A Mac too
/// old to send the words leaves them out, and whoever shows them words the numbers itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    #[serde(flatten)]
    pub stats: Stats,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readings: Vec<Reading>,
}

impl Report {
    pub fn new(stats: Stats) -> Self {
        let readings = stats.readings();
        Self { stats, readings }
    }

    /// The rows to show: as the Mac worded them, or worded here for a Mac that didn't.
    pub fn rows(&self) -> Vec<Reading> {
        if self.readings.is_empty() { self.stats.readings() } else { self.readings.clone() }
    }
}

/// Whether a new look is worth sending: something a person would see change on the card, or the
/// quiet interval has passed since the last one sent.
pub fn worth_sending(last: Option<&Stats>, next: &Stats, since: Duration) -> bool {
    let Some(last) = last else { return true };
    if since >= QUIET_EVERY || last.thermal != next.thermal {
        return true;
    }
    let moved = |a: Option<u64>, b: Option<u64>, by: u64| match (a, b) {
        (Some(a), Some(b)) => a.abs_diff(b) >= by,
        (a, b) => a.is_some() != b.is_some(),
    };
    let memory_step = next.memory.map_or(u64::MAX, |memory| memory.total / 100);
    moved(last.cpu.map(u64::from), next.cpu.map(u64::from), 3)
        || moved(last.memory.map(|m| m.used), next.memory.map(|m| m.used), memory_step)
        || moved(last.network.map(|n| n.received + n.sent), next.network.map(|n| n.received + n.sent), 64 * 1024)
}

/// This Mac's id for `welcome`: read from `file`, or made and kept there the first time. None
/// when it can't be kept, so it never changes between connections.
pub fn machine_id(file: &Path) -> Option<String> {
    if let Ok(id) = std::fs::read_to_string(file) {
        let id = id.trim();
        if id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(id.to_owned());
        }
    }
    let id = super::pairing::random_hex(8)?;
    std::fs::write(file, &id).ok()?;
    Some(id)
}

/// The Mac's model in Apple's words (`Mac mini`) from `system_profiler SPHardwareDataType -json`.
pub fn model_from_profiler(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let name = value.get("SPHardwareDataType")?.get(0)?.get("machine_name")?.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The system's name and version (`macOS 26.1`).
pub fn os_name() -> Option<String> {
    sysinfo::System::os_version().map(|version| format!("macOS {version}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_what_moved_and_otherwise_now_and_then() {
        let calm = Stats { cpu: Some(20), memory: Some(Memory { used: 10_000, total: 100_000 }), ..Default::default() };
        assert!(worth_sending(None, &calm, Duration::ZERO));
        assert!(!worth_sending(Some(&calm), &Stats { cpu: Some(21), ..calm.clone() }, EVERY));
        assert!(worth_sending(Some(&calm), &Stats { cpu: Some(30), ..calm.clone() }, EVERY));
        assert!(worth_sending(Some(&calm), &calm, QUIET_EVERY));
        assert!(worth_sending(Some(&calm), &Stats { thermal: Some(Thermal::Serious), ..calm.clone() }, EVERY));
        let more = Stats { memory: Some(Memory { used: 12_000, total: 100_000 }), ..calm.clone() };
        assert!(worth_sending(Some(&calm), &more, EVERY));
    }

    #[test]
    fn says_sizes_rates_and_times_as_people_read_them() {
        assert_eq!(bytes(12_400_000_000), "12.4 GB");
        assert_eq!(bytes(32_000_000_000), "32 GB");
        assert_eq!(bytes(210_000_000_000), "210 GB");
        assert_eq!(bytes(1_000_000_000_000), "1 TB");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(rate(182_000), "182 KB/s");
        assert_eq!(rate(1_500_000), "1.5 MB/s");
        assert_eq!(uptime(864_000), "10 days");
        assert_eq!(uptime(3_600), "1 hour");
        assert_eq!(uptime(120), "2 minutes");
        assert!(Thermal::Serious.throttled() && !Thermal::Fair.throttled());
    }

    #[test]
    fn keeps_one_machine_id() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("machine-id");
        let id = machine_id(&file).expect("an id");
        assert_eq!(id.len(), 16);
        assert_eq!(machine_id(&file), Some(id));
    }

    #[test]
    fn reads_the_model_and_the_thermal_state() {
        let json = r#"{"SPHardwareDataType":[{"machine_name":"Mac mini","machine_model":"Mac16,10"}]}"#;
        assert_eq!(model_from_profiler(json), Some("Mac mini".into()));
        assert_eq!(model_from_profiler("{}"), None);
        assert_eq!(Thermal::from_raw(2), Some(Thermal::Serious));
        assert_eq!(Thermal::from_raw(9), None);
    }

    #[test]
    fn samples_this_mac() {
        let mut sampler = Sampler::new();
        std::thread::sleep(Duration::from_millis(250));
        let chip = sampler.sample(None, false);
        assert!(chip.cpu.is_some() && chip.memory.is_none() && chip.network.is_none());
        let stats = sampler.sample(None, true);
        assert!(stats.cores.is_some_and(|cores| cores > 0));
        assert!(stats.memory.is_some_and(|memory| memory.used <= memory.total));
        assert!(stats.disk.is_some_and(|disk| disk.free <= disk.total));
        assert!(stats.cpu.is_some_and(|cpu| cpu <= 100));
    }

    #[test]
    fn words_each_reading_for_the_card() {
        let rows = fake(Some(Thermal::Serious)).readings();
        let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["CPU", "Memory", "Disk", "Network", "Heat"]);
        assert_eq!((rows[0].detail.as_str(), rows[0].value.as_str(), rows[0].meter), ("10 cores", "23%", Some(23.)));
        assert_eq!((rows[1].value.as_str(), rows[1].meter), ("12.4 GB of 32 GB", Some(38.8)));
        assert_eq!(
            (rows[2].detail.as_str(), rows[2].value.as_str(), rows[2].meter),
            ("210 GB free", "1 TB", Some(79.))
        );
        assert_eq!((rows[3].value.as_str(), rows[3].meter), ("↓ 182 KB/s   ↑ 40 KB/s", None));
        assert_eq!((rows[4].value.as_str(), rows[4].level), ("Hot, slowing down", Level::Warn));
        assert_eq!(rows[0].level, Level::Normal);
        assert_eq!(Stats::default().readings(), Vec::<Reading>::new());
        assert_eq!(fake(None).about(Some("Mac mini")), "Mac mini · up 10 days");
        assert_eq!(Stats::default().about(None), "");
    }

    #[test]
    fn sends_the_words_with_the_numbers_and_reads_a_mac_without_them() {
        let report = Report::new(Stats { cpu: Some(23), thermal: Some(Thermal::Critical), ..Default::default() });
        let json = serde_json::to_string(&report).expect("serialises");
        assert_eq!(
            json,
            r#"{"cpu":23,"thermal":"critical","readings":[{"label":"CPU","value":"23%","meter":23.0},{"label":"Heat","value":"Too hot, slowing down a lot","level":"alarm"}]}"#
        );
        assert_eq!(serde_json::from_str::<Report>(&json).expect("reads"), report);
        // An older Mac sends only the numbers; a newer one may send a level this one doesn't know.
        let older: Report = serde_json::from_str(r#"{"cpu":23}"#).expect("reads");
        assert_eq!(older.rows(), Stats { cpu: Some(23), ..Default::default() }.readings());
        let newer: Report =
            serde_json::from_str(r#"{"gpu":40,"readings":[{"label":"GPU","value":"40%","level":"glowing"}]}"#)
                .expect("reads");
        assert_eq!((newer.rows()[0].label.as_str(), newer.rows()[0].level), ("GPU", Level::Unknown));
    }

    #[test]
    fn says_its_stats_as_the_protocol_does() {
        let stats = Stats {
            cpu: Some(23),
            cores: Some(10),
            memory: Some(Memory { used: 12_400_000_000, total: 32_000_000_000 }),
            network: Some(Network { received: 182_000, sent: 40_000 }),
            disk: Some(Disk { free: 210_000_000_000, total: 1_000_000_000_000 }),
            thermal: Some(Thermal::Nominal),
            uptime: Some(864_000),
        };
        let json = serde_json::to_string(&stats).expect("serialises");
        assert_eq!(
            json,
            r#"{"cpu":23,"cores":10,"memory":{"used":12400000000,"total":32000000000},"network":{"in":182000,"out":40000},"disk":{"free":210000000000,"total":1000000000000},"thermal":"nominal","uptime":864000}"#
        );
        assert_eq!(serde_json::from_str::<Stats>(&json).expect("reads"), stats);
        assert_eq!(serde_json::to_string(&Stats::default()).expect("serialises"), "{}");
    }
}
