//! What a Mac says about itself to a phone or another Mac (Machines): which Mac it is, and how
//! busy it is (CPU, memory, network, disk) and how hot (macOS's thermal state). Exact
//! temperatures need an administrator, so they aren't here.

use serde::{Deserialize, Serialize};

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

#[cfg(test)]
mod tests {
    use super::*;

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
