//! What a Mac says about itself to a phone or another Mac (Machines): which Mac it is, and how
//! busy it is (CPU, GPU, memory and its pressure, network, disk and its activity), how hot (macOS's
//! thermal state) and, on a laptop, its battery. Exact temperatures need an administrator, so they
//! aren't here.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::system_tools;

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
    /// The busiest GPU's use, in whole percent (0–100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<Memory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<Disk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_io: Option<DiskIo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal: Option<Thermal>,
    /// None on a Mac without a battery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
    /// Seconds since the Mac started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime: Option<u64>,
    /// What the Mac that read this has, when it's this one: its card then has a row for each from
    /// the start. Not sent: the readings go worded.
    #[serde(skip)]
    pub has: Option<Has>,
}

/// The parts not every Mac has, found once: whether a row is there is the Mac's doing, never
/// whether its reading has come yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Has {
    pub gpu: bool,
    pub battery: bool,
}

/// Memory in bytes: what's in use (as Activity Monitor's Memory Used), of the whole, and how hard
/// the system is pressed for it. A Mac can fill its memory and be fine; pressure is what says it
/// isn't.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<Pressure>,
    /// Swap in use, of what the system has set aside so far; left out while there's none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<Swap>,
}

/// The system's memory pressure, as Activity Monitor's graph colours it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pressure {
    Normal,
    Warn,
    Critical,
}

/// Swap in bytes: what's in use of the swap files macOS has made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swap {
    pub used: u64,
    pub total: u64,
}

/// Bytes a second read from and written to every disk, since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskIo {
    pub read: u64,
    pub write: u64,
}

/// A laptop's battery: how full, whether it charges and whether it's plugged in (a full battery
/// on power doesn't charge), and minutes to full while charging or to empty on battery, when macOS
/// knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub on_power: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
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
    /// The disks' bytes read and written at the last look, for the same.
    disk_bytes: Option<(u64, u64)>,
    /// The battery as last read, and when: it changes slowly, so it's read every `BATTERY_EVERY`.
    battery: Option<(Instant, Option<Battery>)>,
    has: Has,
    /// The last whole look, each part the last known, and when it was: what a card opens with.
    known: Stats,
    known_at: Option<Instant>,
}

/// How often the battery is read again.
const BATTERY_EVERY: Duration = Duration::from_secs(30);
/// How often the whole Mac is read while nothing shows it, so a card opens with every reading.
const UNWATCHED_EVERY: Duration = Duration::from_secs(30);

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
        let battery = system_tools::ioreg("AppleSmartBattery").as_deref().and_then(system_tools::battery);
        let gpu = system_tools::ioreg("IOAccelerator").as_deref().and_then(system_tools::gpu);
        Self {
            system,
            networks: sysinfo::Networks::new_with_refreshed_list(),
            disks: sysinfo::Disks::new_with_refreshed_list(),
            last: Some(Instant::now()),
            // Counted from here, so the first whole look has rates already.
            disk_bytes: system_tools::ioreg("IOBlockStorageDriver").as_deref().and_then(system_tools::disk_bytes),
            battery: Some((Instant::now(), battery)),
            has: Has { gpu: gpu.is_some(), battery: battery.is_some() },
            known: Stats::default(),
            known_at: None,
        }
    }

    /// One look, always whole: `thermal` comes from the app, which asks macOS for it. While
    /// `watched` (a card, a phone or a linked Mac shows it) everything is read; otherwise the CPU
    /// and heat a chip shows, which cost next to nothing, over what was last read of the rest, and
    /// that is read again every `UNWATCHED_EVERY`.
    pub fn sample(&mut self, thermal: Option<Thermal>, watched: bool) -> Stats {
        self.system.refresh_cpu_usage();
        let cpus = self.system.cpus().len();
        let chip = Stats {
            cpu: (cpus > 0).then(|| percent(self.system.global_cpu_usage())),
            cores: u16::try_from(cpus).ok().filter(|cores| *cores > 0),
            thermal,
            ..Stats::default()
        };
        if watched || self.known_at.is_none_or(|at| at.elapsed() >= UNWATCHED_EVERY) {
            let read = self.read_the_rest();
            self.known = read.over(&self.known);
            self.known_at = Some(Instant::now());
        }
        Stats { has: Some(self.has), ..chip.over(&self.known) }
    }

    /// Everything but the CPU and the heat.
    fn read_the_rest(&mut self) -> Stats {
        self.system.refresh_memory();
        self.networks.refresh();
        self.disks.refresh();
        let now = Instant::now();
        let seconds = self.last.map(|last| now.duration_since(last).as_secs_f64()).filter(|s| *s > 0.1);
        if seconds.is_some() || self.last.is_none() {
            self.last = Some(now);
        }
        let total = self.system.total_memory();
        let (received, sent) = self
            .networks
            .iter()
            .filter(|(name, _)| !name.starts_with("lo"))
            .fold((0, 0), |(received, sent), (_, data)| (received + data.received(), sent + data.transmitted()));
        // The startup disk; on APFS its free space is the whole container's, as Finder shows.
        let disk = self.disks.iter().find(|disk| disk.mount_point() == Path::new("/"));
        let disk_bytes = system_tools::ioreg("IOBlockStorageDriver").as_deref().and_then(system_tools::disk_bytes);
        // A disk ejected since the last look takes its bytes with it: that look says nothing.
        let disk_io = match (self.disk_bytes, disk_bytes, seconds) {
            (Some((read, write)), Some((now_read, now_write)), Some(seconds))
                if now_read >= read && now_write >= write =>
            {
                Some(DiskIo {
                    read: per_second(now_read - read, seconds),
                    write: per_second(now_write - write, seconds),
                })
            }
            _ => None,
        };
        if seconds.is_some() {
            self.disk_bytes = disk_bytes;
        }
        let swap =
            Some(Swap { used: self.system.used_swap(), total: self.system.total_swap() }).filter(|swap| swap.total > 0);
        let pressure = system_tools::run("/usr/sbin/sysctl", &["-n", "kern.memorystatus_vm_pressure_level"])
            .as_deref()
            .and_then(system_tools::pressure);
        Stats {
            gpu: system_tools::ioreg("IOAccelerator").as_deref().and_then(system_tools::gpu),
            memory: (total > 0).then(|| Memory { used: self.system.used_memory(), total, pressure, swap }),
            network: seconds
                .map(|seconds| Network { received: per_second(received, seconds), sent: per_second(sent, seconds) }),
            disk: disk.map(|disk| Disk { free: disk.available_space(), total: disk.total_space() }),
            disk_io,
            battery: self.battery(now),
            uptime: Some(sysinfo::System::uptime()).filter(|uptime| *uptime > 0),
            ..Stats::default()
        }
    }

    /// The battery, read again once the last reading is `BATTERY_EVERY` old.
    fn battery(&mut self, now: Instant) -> Option<Battery> {
        match self.battery {
            Some((at, battery)) if now.duration_since(at) < BATTERY_EVERY => battery,
            _ => {
                let battery = system_tools::ioreg("AppleSmartBattery").as_deref().and_then(system_tools::battery);
                self.battery = Some((now, battery));
                battery
            }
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

/// What this Mac's startup disk has free, as `Stats::disk` says it. Blocks.
pub fn free_space() -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks.iter().find(|disk| disk.mount_point() == Path::new("/")).map(sysinfo::Disk::available_space)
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

/// Made-up stats for spikes and screenshots (`AKYBA_FAKE_STATS=1`): a laptop at work, so the
/// battery shows too.
pub fn fake(thermal: Option<Thermal>) -> Stats {
    Stats {
        cpu: Some(23),
        cores: Some(10),
        gpu: Some(31),
        memory: Some(Memory {
            used: 12_400_000_000,
            total: 32_000_000_000,
            pressure: Some(Pressure::Normal),
            swap: Some(Swap { used: 1_400_000_000, total: 2_000_000_000 }),
        }),
        network: Some(Network { received: 182_000, sent: 40_000 }),
        disk: Some(Disk { free: 210_000_000_000, total: 1_000_000_000_000 }),
        disk_io: Some(DiskIo { read: 2_400_000, write: 512_000 }),
        thermal: thermal.or(Some(Thermal::Nominal)),
        battery: Some(Battery { percent: 84, charging: true, on_power: true, minutes: Some(90) }),
        uptime: Some(864_000),
        has: None,
    }
}

/// What stands in a row for a reading that hasn't come yet, where its value will be.
const UNREAD: &str = "–";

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
    /// An icon before the value, saying its state where words would (the battery's): an icon's
    /// name in Akyba's set. A phone or Mac that doesn't know the field shows the value alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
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
        Self {
            label: label.to_owned(),
            detail: detail.into(),
            value: value.into(),
            meter: None,
            level: Level::Normal,
            icon: None,
        }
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

impl From<Pressure> for Level {
    fn from(pressure: Pressure) -> Self {
        match pressure {
            Pressure::Normal => Self::Normal,
            Pressure::Warn => Self::Warn,
            Pressure::Critical => Self::Alarm,
        }
    }
}

impl Pressure {
    /// In words beside the memory, once it's worth saying.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Normal => None,
            Self::Warn => Some("Pressure high"),
            Self::Critical => Some("Pressure critical"),
        }
    }
}

impl Battery {
    /// How long it has, beside its percent: `1 h 30 min to full` while charging, `3 h 12 min
    /// left` on battery; nothing when macOS doesn't know. What it's doing is its icon's to say.
    pub fn words(self) -> String {
        let time = self.minutes.map(minutes);
        match (self.charging, self.on_power, time) {
            (true, _, Some(time)) => format!("{time} to full"),
            (false, false, Some(time)) => format!("{time} left"),
            _ => String::new(),
        }
    }

    /// Where its power comes from, as an icon before the percent: charging, or on power and not
    /// charging (full, or held there). On battery nothing: the percent and the time say enough.
    pub fn icon(self) -> Option<&'static str> {
        match (self.charging, self.on_power) {
            (true, _) => Some("bolt"),
            (false, true) => Some("plug"),
            (false, false) => None,
        }
    }

    /// Orange once it's low and nothing charges it.
    pub fn level(self) -> Level {
        if !self.on_power && self.percent <= 10 { Level::Warn } else { Level::Normal }
    }
}

/// A time left, as `45 min`, `2 h` or `1 h 30 min`.
fn minutes(count: u32) -> String {
    match (count / 60, count % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl Stats {
    /// This look, with `last`'s reading for each part this one couldn't read: a rate that needs
    /// two looks, say, stays the last known.
    #[must_use]
    pub fn over(self, last: &Self) -> Self {
        Self {
            cpu: self.cpu.or(last.cpu),
            cores: self.cores.or(last.cores),
            gpu: self.gpu.or(last.gpu),
            memory: self.memory.or(last.memory),
            network: self.network.or(last.network),
            disk: self.disk.or(last.disk),
            disk_io: self.disk_io.or(last.disk_io),
            thermal: self.thermal.or(last.thermal),
            battery: self.battery.or(last.battery),
            uptime: self.uptime.or(last.uptime),
            has: self.has.or(last.has),
        }
    }

    /// The card's rows, in the order it shows them. Of this Mac (`has`) every row it will ever
    /// have, a reading still to come as "–" in its place, so the card opens whole and never
    /// jumps; of another, a part it didn't send has no row.
    pub fn readings(&self) -> Vec<Reading> {
        let whole = self.has.is_some();
        let has = self.has.unwrap_or_default();
        let mut rows = Vec::new();
        let unread = |label: &str, value: &str| Reading::new(label, "", value);
        if let Some(cpu) = self.cpu {
            let cores = self.cores.map(|cores| format!("{cores} cores")).unwrap_or_default();
            rows.push(Reading::new("CPU", cores, format!("{cpu}%")).metered(f64::from(cpu)));
        } else if whole {
            rows.push(unread("CPU", UNREAD).metered(0.));
        }
        if let Some(gpu) = self.gpu {
            rows.push(Reading::new("GPU", "", format!("{gpu}%")).metered(f64::from(gpu)));
        } else if has.gpu {
            rows.push(unread("GPU", UNREAD).metered(0.));
        }
        if let Some(memory) = self.memory {
            let value = format!("{} of {}", bytes(memory.used), bytes(memory.total));
            // Full memory is fine on a Mac; pressure is what says it isn't, so it colours the value.
            let pressed = memory.pressure.and_then(Pressure::words);
            let swap = memory.swap.filter(|swap| swap.used > 0).map(|swap| format!("{} swap", bytes(swap.used)));
            let detail = [pressed.map(str::to_owned), swap].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let level = memory.pressure.map_or(Level::Normal, Level::from);
            rows.push(Reading {
                level,
                ..Reading::new("Memory", detail, value).metered(share(memory.used, memory.total))
            });
        } else if whole {
            rows.push(unread("Memory", UNREAD).metered(0.));
        }
        if let Some(disk) = self.disk {
            let used = share(disk.total.saturating_sub(disk.free), disk.total);
            rows.push(Reading::new("Disk", format!("{} free", bytes(disk.free)), bytes(disk.total)).metered(used));
        } else if whole {
            rows.push(unread("Disk", UNREAD).metered(0.));
        }
        if let Some(io) = self.disk_io {
            let value = format!("Read {}   Write {}", rate(io.read), rate(io.write));
            rows.push(Reading::new("Disk activity", "", value));
        } else if whole {
            rows.push(unread("Disk activity", &format!("Read {UNREAD}   Write {UNREAD}")));
        }
        if let Some(network) = self.network {
            let value = format!("↓ {}   ↑ {}", rate(network.received), rate(network.sent));
            rows.push(Reading::new("Network", "", value));
        } else if whole {
            rows.push(unread("Network", &format!("↓ {UNREAD}   ↑ {UNREAD}")));
        }
        if let Some(battery) = self.battery {
            rows.push(Reading {
                level: battery.level(),
                icon: battery.icon().map(str::to_owned),
                ..Reading::new("Battery", battery.words(), format!("{}%", battery.percent))
            });
        } else if has.battery {
            rows.push(unread("Battery", UNREAD));
        }
        if let Some(thermal) = self.thermal {
            rows.push(Reading { level: thermal.into(), ..Reading::new("Heat", "", thermal.words()) });
        } else if whole {
            rows.push(unread("Heat", UNREAD));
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
    let pressure = |stats: &Stats| stats.memory.and_then(|memory| memory.pressure);
    let power = |stats: &Stats| stats.battery.map(|battery| (battery.charging, battery.on_power));
    if since >= QUIET_EVERY
        || last.thermal != next.thermal
        || pressure(last) != pressure(next)
        || power(last) != power(next)
    {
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
        || moved(last.gpu.map(u64::from), next.gpu.map(u64::from), 3)
        || moved(last.disk_io.map(|io| io.read + io.write), next.disk_io.map(|io| io.read + io.write), 1_000_000)
        || moved(last.battery.map(|b| u64::from(b.percent)), next.battery.map(|b| u64::from(b.percent)), 1)
}

/// This Mac's id for `welcome`: read from `file`, or made and kept there the first time. None
/// when it can't be kept, so it never changes between connections.
pub fn machine_id(file: &Path) -> Option<String> {
    if let Ok(id) = std::fs::read_to_string(file) {
        let id = id.trim();
        if is_machine_id(id) {
            return Some(id.to_owned());
        }
    }
    let id = super::pairing::random_hex(8)?;
    std::fs::write(file, &id).ok()?;
    Some(id)
}

/// Whether `id` looks like a Mac's id: 16 hex characters.
pub fn is_machine_id(id: &str) -> bool {
    id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit())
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
        let memory = |used| Memory { used, total: 100_000, pressure: Some(Pressure::Normal), swap: None };
        let calm = Stats { cpu: Some(20), memory: Some(memory(10_000)), ..Default::default() };
        assert!(worth_sending(None, &calm, Duration::ZERO));
        assert!(!worth_sending(Some(&calm), &Stats { cpu: Some(21), ..calm.clone() }, EVERY));
        assert!(worth_sending(Some(&calm), &Stats { cpu: Some(30), ..calm.clone() }, EVERY));
        assert!(worth_sending(Some(&calm), &calm, QUIET_EVERY));
        assert!(worth_sending(Some(&calm), &Stats { thermal: Some(Thermal::Serious), ..calm.clone() }, EVERY));
        let more = Stats { memory: Some(memory(12_000)), ..calm.clone() };
        assert!(worth_sending(Some(&calm), &more, EVERY));
        let pressed =
            Stats { memory: Some(Memory { pressure: Some(Pressure::Warn), ..memory(10_000) }), ..calm.clone() };
        assert!(worth_sending(Some(&calm), &pressed, EVERY));
        let drawing = Stats { gpu: Some(30), ..calm.clone() };
        assert!(!worth_sending(Some(&drawing), &Stats { gpu: Some(32), ..calm.clone() }, EVERY));
        assert!(worth_sending(Some(&drawing), &Stats { gpu: Some(40), ..calm.clone() }, EVERY));
        let battery = Battery { percent: 80, charging: false, on_power: false, minutes: Some(200) };
        let on_battery = Stats { battery: Some(battery), ..calm.clone() };
        assert!(!worth_sending(
            Some(&on_battery),
            &Stats { battery: Some(Battery { minutes: Some(190), ..battery }), ..calm.clone() },
            EVERY
        ));
        assert!(worth_sending(
            Some(&on_battery),
            &Stats { battery: Some(Battery { percent: 79, ..battery }), ..calm.clone() },
            EVERY
        ));
        assert!(worth_sending(
            Some(&on_battery),
            &Stats { battery: Some(Battery { on_power: true, ..battery }), ..calm.clone() },
            EVERY
        ));
        let reading = Stats { disk_io: Some(DiskIo { read: 100_000, write: 0 }), ..calm.clone() };
        assert!(!worth_sending(
            Some(&reading),
            &Stats { disk_io: Some(DiskIo { read: 600_000, write: 0 }), ..calm.clone() },
            EVERY
        ));
        assert!(worth_sending(
            Some(&reading),
            &Stats { disk_io: Some(DiskIo { read: 5_000_000, write: 0 }), ..calm.clone() },
            EVERY
        ));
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
    fn a_card_has_all_its_rows_before_the_readings_come() {
        let labels = |stats: &Stats| stats.readings().into_iter().map(|row| row.label).collect::<Vec<_>>();
        let laptop = Has { gpu: true, battery: true };
        let unread = Stats { has: Some(laptop), ..Stats::default() };
        let read = fake(None);
        assert_eq!(labels(&unread), labels(&read), "the same rows, read or not");
        let metered = |stats: &Stats| stats.readings().iter().map(|row| row.meter.is_some()).collect::<Vec<_>>();
        assert_eq!(metered(&unread), metered(&read), "and as tall");
        assert_eq!(unread.readings()[4].value, "Read –   Write –");
        let desktop = Stats { has: Some(Has { gpu: true, battery: false }), ..Stats::default() };
        assert!(!labels(&desktop).contains(&"Battery".to_owned()), "no battery, no row, ever");
        assert!(Stats::default().readings().is_empty(), "another Mac's: only what it sent");
    }

    #[test]
    fn a_part_that_couldnt_be_read_stays_the_last_known() {
        let last = fake(None);
        let next = Stats { cpu: Some(50), ..Stats::default() }.over(&last);
        assert_eq!((next.cpu, next.network, next.disk_io), (Some(50), last.network, last.disk_io));
    }

    #[test]
    fn samples_this_mac() {
        let mut sampler = Sampler::new();
        std::thread::sleep(Duration::from_millis(250));
        let first = sampler.sample(None, false);
        assert!(first.cpu.is_some() && first.memory.is_some(), "the first look is whole, though nothing shows it");
        assert!(first.network.is_some() && first.disk_io.is_some(), "with rates, counted from the start");
        let quiet = sampler.sample(None, false);
        assert_eq!((quiet.memory, quiet.disk_io), (first.memory, first.disk_io), "then the last known stands");
        let stats = sampler.sample(None, true);
        assert!(stats.cores.is_some_and(|cores| cores > 0));
        assert!(stats.memory.is_some_and(|memory| memory.pressure.is_some()));
        assert!(stats.disk_io.is_some(), "a look too soon for a rate keeps the last");
        std::thread::sleep(Duration::from_millis(150));
        let next = sampler.sample(None, true);
        assert!(next.disk_io.is_some() && next.network.is_some(), "the disks' bytes, compared with the last look");
        assert!(stats.gpu.is_none_or(|gpu| gpu <= 100));
        assert!(stats.memory.is_some_and(|memory| memory.used <= memory.total));
        assert!(stats.disk.is_some_and(|disk| disk.free <= disk.total));
        assert!(stats.cpu.is_some_and(|cpu| cpu <= 100));
    }

    #[test]
    fn words_each_reading_for_the_card() {
        let rows = fake(Some(Thermal::Serious)).readings();
        let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["CPU", "GPU", "Memory", "Disk", "Disk activity", "Network", "Battery", "Heat"]);
        assert_eq!((rows[0].detail.as_str(), rows[0].value.as_str(), rows[0].meter), ("10 cores", "23%", Some(23.)));
        assert_eq!((rows[1].value.as_str(), rows[1].meter), ("31%", Some(31.)));
        assert_eq!(
            (rows[2].detail.as_str(), rows[2].value.as_str(), rows[2].meter),
            ("1.4 GB swap", "12.4 GB of 32 GB", Some(38.8))
        );
        assert_eq!(
            (rows[3].detail.as_str(), rows[3].value.as_str(), rows[3].meter),
            ("210 GB free", "1 TB", Some(79.))
        );
        assert_eq!((rows[4].value.as_str(), rows[4].meter), ("Read 2.4 MB/s   Write 512 KB/s", None));
        assert_eq!((rows[5].value.as_str(), rows[5].meter), ("↓ 182 KB/s   ↑ 40 KB/s", None));
        assert_eq!((rows[6].detail.as_str(), rows[6].value.as_str()), ("1 h 30 min to full", "84%"));
        assert_eq!(rows[6].icon.as_deref(), Some("bolt"));
        assert_eq!((rows[7].value.as_str(), rows[7].level), ("Hot, slowing down", Level::Warn));
        assert_eq!(rows[0].level, Level::Normal);
        assert_eq!(Stats::default().readings(), Vec::<Reading>::new());
        assert_eq!(fake(None).about(Some("Mac mini")), "Mac mini · up 10 days");
        assert_eq!(Stats::default().about(None), "");
    }

    #[test]
    fn words_memory_pressure_and_the_battery() {
        let pressed = |pressure| Stats {
            memory: Some(Memory {
                used: 30,
                total: 32,
                pressure: Some(pressure),
                swap: Some(Swap { used: 0, total: 1 }),
            }),
            ..Default::default()
        };
        let row = &pressed(Pressure::Warn).readings()[0];
        assert_eq!((row.detail.as_str(), row.level), ("Pressure high", Level::Warn));
        let row = &pressed(Pressure::Critical).readings()[0];
        assert_eq!((row.detail.as_str(), row.level), ("Pressure critical", Level::Alarm));
        assert_eq!(pressed(Pressure::Normal).readings()[0].detail, "");
        let battery = Battery { percent: 9, charging: false, on_power: false, minutes: Some(45) };
        assert_eq!((battery.words(), battery.level()), ("45 min left".to_owned(), Level::Warn));
        assert_eq!(Battery { minutes: Some(192), ..battery }.words(), "3 h 12 min left");
        assert_eq!(Battery { minutes: None, ..battery }.words(), "", "no time known: the icon says it all");
        assert_eq!(battery.icon(), None, "on battery: no icon");
        let plugged = Battery { percent: 100, charging: false, on_power: true, minutes: None };
        assert_eq!((plugged.words(), plugged.level(), plugged.icon()), (String::new(), Level::Normal, Some("plug")));
        let charging = Battery { charging: true, minutes: Some(120), ..plugged };
        assert_eq!((charging.words().as_str(), charging.icon()), ("2 h to full", Some("bolt")));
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
        let stats = fake(None);
        let json = serde_json::to_string(&stats).expect("serialises");
        assert_eq!(
            json,
            r#"{"cpu":23,"cores":10,"gpu":31,"memory":{"used":12400000000,"total":32000000000,"pressure":"normal","swap":{"used":1400000000,"total":2000000000}},"network":{"in":182000,"out":40000},"disk":{"free":210000000000,"total":1000000000000},"disk_io":{"read":2400000,"write":512000},"thermal":"nominal","battery":{"percent":84,"charging":true,"on_power":true,"minutes":90},"uptime":864000}"#
        );
        assert_eq!(serde_json::from_str::<Stats>(&json).expect("reads"), stats);
        // What an older Mac sends still reads, the new readings unknown.
        let older = r#"{"cpu":23,"memory":{"used":12400000000,"total":32000000000},"disk":{"free":1,"total":2}}"#;
        let older = serde_json::from_str::<Stats>(older).expect("reads");
        assert_eq!(older.memory.and_then(|memory| memory.pressure), None);
        assert_eq!((older.gpu, older.disk_io, older.battery), (None, None, None));
        assert_eq!(serde_json::to_string(&Stats::default()).expect("serialises"), "{}");
    }
}
