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

    /// One look; `thermal` comes from the app, which asks macOS for it.
    pub fn sample(&mut self, thermal: Option<Thermal>) -> Stats {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.networks.refresh();
        self.disks.refresh();
        let now = Instant::now();
        let seconds = self.last.map(|last| now.duration_since(last).as_secs_f64()).filter(|s| *s > 0.1);
        self.last = Some(now);
        let cpus = self.system.cpus().len();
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
        let stats = sampler.sample(None);
        assert!(stats.cores.is_some_and(|cores| cores > 0));
        assert!(stats.memory.is_some_and(|memory| memory.used <= memory.total));
        assert!(stats.disk.is_some_and(|disk| disk.free <= disk.total));
        assert!(stats.cpu.is_some_and(|cpu| cpu <= 100));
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
