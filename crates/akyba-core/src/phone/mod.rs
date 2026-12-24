//! The Phone feature's logic that needs no network: what phones and Akyba say to each other
//! ([`protocol`]), and which of the Mac's addresses is its Tailscale one. Phones reach Akyba only there, so the server never listens where a café's Wi-Fi could
//! reach it.

use std::net::IpAddr;

pub mod add;
pub mod changes;
pub mod commands;
pub mod conversation;
pub mod delivery;
pub mod file;
pub mod folder;
pub mod pairing;
pub mod protocol;
pub mod push;
pub mod quiet;
pub mod remote;
pub mod repo_files;
pub mod review;
pub mod servers;
pub mod simulators;
pub mod stats;
pub mod status;
pub mod subagents;
pub mod system_tools;
pub mod upload;

/// Whether `ip` is one Tailscale gives devices: IPv4 from the shared address space `100.64.0.0/10`,
/// IPv6 from Tailscale's own `fd7a:115c:a1e0::/48`.
pub fn is_tailscale(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            first == 100 && (64..128).contains(&second)
        }
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// The Mac's Tailscale address among its interfaces' (name, address) pairs, IPv4 first: it's
/// shorter to read and type.
///
/// Other VPNs use the same IPv4 range (and can run beside Tailscale), so an IPv4
/// address counts only on the interface that also has Tailscale's own IPv6 address.
pub fn tailscale_address<'a>(interfaces: impl IntoIterator<Item = (&'a str, IpAddr)>) -> Option<IpAddr> {
    let interfaces: Vec<(&str, IpAddr)> = interfaces.into_iter().collect();
    let (name, ipv6) = interfaces.iter().copied().find(|(_, ip)| ip.is_ipv6() && is_tailscale(*ip))?;
    let ipv4 = interfaces.iter().find(|(other, ip)| *other == name && ip.is_ipv4() && is_tailscale(*ip));
    Some(ipv4.map_or(ipv6, |(_, ip)| *ip))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("a valid address")
    }

    #[test]
    fn knows_tailscale_addresses() {
        assert!(is_tailscale(ip("100.64.0.1")));
        assert!(is_tailscale(ip("100.101.102.103")));
        assert!(is_tailscale(ip("100.127.255.254")));
        assert!(is_tailscale(ip("fd7a:115c:a1e0::1")));
        assert!(!is_tailscale(ip("100.63.0.1")));
        assert!(!is_tailscale(ip("100.128.0.1")));
        assert!(!is_tailscale(ip("192.168.1.20")));
        assert!(!is_tailscale(ip("127.0.0.1")));
        assert!(!is_tailscale(ip("fd7a:115c:a1e1::1")));
    }

    #[test]
    fn picks_the_ipv4_address_beside_tailscales_ipv6() {
        // As on a real Mac: another VPN's interface in the same IPv4 range, listed first.
        let interfaces = [
            ("en0", ip("192.168.1.20")),
            ("utun100", ip("100.109.138.103")),
            ("utun88", ip("100.90.242.7")),
            ("utun88", ip("fd7a:115c:a1e0::5932:f208")),
            ("lo0", ip("127.0.0.1")),
        ];
        assert_eq!(tailscale_address(interfaces), Some(ip("100.90.242.7")));
    }

    #[test]
    fn falls_back_to_the_ipv6_address_and_never_to_another_vpn() {
        assert_eq!(tailscale_address([("utun88", ip("fd7a:115c:a1e0::5"))]), Some(ip("fd7a:115c:a1e0::5")));
        assert_eq!(tailscale_address([("utun100", ip("100.109.138.103")), ("en0", ip("192.168.1.20"))]), None);
    }
}
