//! Picks the local IPv4 networks a laser may be on.
//!
//! This is shared by the Send to Laser pairing dialog and by network discovery. It is deliberately
//! conservative: only normal RFC1918 addresses on real interfaces are offered, virtual/VPN/container
//! adapters are ignored, and APIPA is used only when there is no normal private address.
//!
//! Discovery never scans a whole /8, /12 or /16. For a prefix wider than /24 (for example a /16 home
//! network) only the /24 that contains this computer's address is scanned. More specific prefixes
//! (/25 to /30) are honoured. Each network is capped at [`MAX_SCAN_HOSTS`] candidate addresses.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};

use serde::Serialize;

/// The most addresses one discovery network may probe.
pub const MAX_SCAN_HOSTS: usize = 256;

/// One address the desktop may offer, for example to the Send to Laser phone remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LanAddress {
    pub ip: String,
    pub name: String,
}

/// A local IPv4 address and the netmask its adapter reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceAddress {
    pub name: String,
    pub ip: Ipv4Addr,
    pub netmask: Ipv4Addr,
}

impl InterfaceAddress {
    pub fn new(name: impl Into<String>, ip: Ipv4Addr, netmask: Ipv4Addr) -> Self {
        Self {
            name: name.into(),
            ip,
            netmask,
        }
    }
}

/// One bounded set of hosts to probe, belonging to one local interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanNetwork {
    pub interface_name: String,
    pub interface_ip: Ipv4Addr,
    pub prefix_len: u8,
    /// Candidate host addresses. Network, broadcast and this computer's own address are left out.
    pub hosts: Vec<Ipv4Addr>,
}

/// Adapter names that reliably identify a virtual, VPN, container or loopback adapter.
///
/// This is intentionally conservative: a real Wi-Fi or Ethernet adapter with an ordinary name
/// is kept. A private address on an identifiable virtual adapter is not used because a laser on
/// the home Wi-Fi usually cannot reach it (and a subnet scan there would be noise).
const VIRTUAL_ADAPTER_HINTS: &[&str] = &[
    "tailscale",
    "wireguard",
    "zerotier",
    "openvpn",
    "nordlynx",
    "mullvad",
    "hamachi",
    "radmin",
    "vpn",
    "docker",
    "vbox",
    "virtualbox",
    "vmware",
    "hyper-v",
    "vethernet",
    "wsl",
    "tun",
    "tap",
    "virtual",
    "loopback",
    "bluetooth",
    "npcap",
];

pub fn is_virtual_adapter(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VIRTUAL_ADAPTER_HINTS
        .iter()
        .any(|hint| lower.contains(hint))
}

/// Normal private IPv4 addresses (10/8, 172.16/12, 192.168/16) are preferred. APIPA
/// (169.254/16) is used only when no normal private address exists, as a last resort. Public,
/// loopback and unspecified addresses are never returned.
fn chosen_interfaces(interfaces: &[InterfaceAddress]) -> Vec<&InterfaceAddress> {
    let mut normal = Vec::new();
    let mut link_local = Vec::new();

    for interface in interfaces {
        if is_virtual_adapter(&interface.name) {
            continue;
        }
        let ip = interface.ip;
        if ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        if ip.is_private() {
            normal.push(interface);
        } else if ip.is_link_local() {
            link_local.push(interface);
        }
    }

    if normal.is_empty() {
        link_local
    } else {
        normal
    }
}

/// Candidate addresses for the Send to Laser pairing dialog, sorted and deduplicated.
pub fn lan_addresses(interfaces: &[InterfaceAddress]) -> Vec<LanAddress> {
    let mut chosen: Vec<(Ipv4Addr, LanAddress)> = chosen_interfaces(interfaces)
        .into_iter()
        .map(|interface| {
            (
                interface.ip,
                LanAddress {
                    ip: interface.ip.to_string(),
                    name: interface.name.clone(),
                },
            )
        })
        .collect();
    chosen.sort_by_key(|(ip, _)| u32::from(*ip));
    chosen.dedup_by(|(_, a), (_, b)| a.ip == b.ip);
    chosen.into_iter().map(|(_, entry)| entry).collect()
}

/// The bounded networks discovery may probe. Hosts shared by two adapters are scanned once.
pub fn scan_networks(interfaces: &[InterfaceAddress]) -> Vec<ScanNetwork> {
    let chosen = chosen_interfaces(interfaces);
    let local_ips: HashSet<Ipv4Addr> = chosen.iter().map(|interface| interface.ip).collect();
    let mut seen_hosts: HashSet<Ipv4Addr> = HashSet::new();
    let mut networks = Vec::new();

    for interface in chosen {
        let (network, prefix_len) = scan_prefix(interface);
        let hosts: Vec<Ipv4Addr> = hosts_in(interface.ip, network, prefix_len)
            .into_iter()
            .filter(|host| !local_ips.contains(host) && seen_hosts.insert(*host))
            .take(MAX_SCAN_HOSTS)
            .collect();
        if hosts.is_empty() {
            continue;
        }
        networks.push(ScanNetwork {
            interface_name: interface.name.clone(),
            interface_ip: interface.ip,
            prefix_len,
            hosts,
        });
    }

    networks
}

/// The /24 containing the address for wide prefixes, or the adapter's own prefix when it is /24
/// or narrower. The returned network is always the network address (host bits cleared).
fn scan_prefix(interface: &InterfaceAddress) -> (Ipv4Addr, u8) {
    let reported = prefix_from_netmask(interface.netmask).unwrap_or(24);
    if reported < 24 {
        let network = Ipv4Addr::from(u32::from(interface.ip) & 0xFFFF_FF00);
        (network, 24)
    } else {
        (network_address(interface.ip, reported), reported.min(32))
    }
}

fn network_address(ip: Ipv4Addr, prefix_len: u8) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) & mask_for_prefix(prefix_len))
}

fn mask_for_prefix(prefix_len: u8) -> u32 {
    if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_len.min(32))
    }
}

/// Returns the prefix length for a contiguous netmask, or `None` for a mask with holes.
fn prefix_from_netmask(netmask: Ipv4Addr) -> Option<u8> {
    let bits = u32::from(netmask);
    let inverted = !bits;
    if inverted & inverted.wrapping_add(1) != 0 {
        return None;
    }
    Some(bits.count_ones() as u8)
}

fn hosts_in(own: Ipv4Addr, network: Ipv4Addr, prefix_len: u8) -> Vec<Ipv4Addr> {
    if prefix_len >= 31 {
        return Vec::new();
    }
    let size = 1u64 << (32 - prefix_len);
    let network = u64::from(u32::from(network));
    let broadcast = network + size - 1;
    let own = u64::from(u32::from(own));
    ((network + 1)..broadcast)
        .filter(|address| *address != own)
        .take(MAX_SCAN_HOSTS)
        .map(|address| Ipv4Addr::from(address as u32))
        .collect()
}

fn mapped_interfaces(interfaces: Vec<if_addrs::Interface>) -> Vec<InterfaceAddress> {
    interfaces
        .into_iter()
        .filter_map(|interface| match interface.addr {
            if_addrs::IfAddr::V4(address) => Some(InterfaceAddress::new(
                interface.name,
                address.ip,
                address.netmask,
            )),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect()
}

/// The computer's currently usable addresses, for pairing a phone.
pub fn collect_lan_addresses() -> Result<Vec<LanAddress>, String> {
    let interfaces = if_addrs::get_if_addrs().map_err(|error| {
        format!("Could not inspect this computer's network interfaces: {error}")
    })?;
    Ok(lan_addresses(&mapped_interfaces(interfaces)))
}

/// The bounded private networks discovery should search.
pub fn collect_scan_networks() -> Result<Vec<ScanNetwork>, String> {
    let interfaces = if_addrs::get_if_addrs().map_err(|error| {
        format!("Could not inspect this computer's network interfaces: {error}")
    })?;
    Ok(scan_networks(&mapped_interfaces(interfaces)))
}

/// Kept here so callers that only need to test an address do not have to know about adapters.
pub fn is_private_ipv4(address: IpAddr) -> bool {
    matches!(address, IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() && ip.is_private())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(name: &str, ip: &str, netmask: &str) -> InterfaceAddress {
        InterfaceAddress::new(name, ip.parse().unwrap(), netmask.parse().unwrap())
    }

    fn ips(addresses: &[LanAddress]) -> Vec<&str> {
        addresses
            .iter()
            .map(|address| address.ip.as_str())
            .collect()
    }

    fn all_hosts(networks: &[ScanNetwork]) -> Vec<Ipv4Addr> {
        networks
            .iter()
            .flat_map(|network| network.hosts.iter().copied())
            .collect()
    }

    #[test]
    fn normal_private_addresses_are_preferred_and_public_addresses_are_ignored() {
        let addresses = lan_addresses(&[
            interface("Ethernet", "192.168.1.20", "255.255.255.0"),
            interface("Wi-Fi", "10.0.0.5", "255.0.0.0"),
            interface("Office", "172.20.10.2", "255.255.240.0"),
            interface("Loopback", "127.0.0.1", "255.0.0.0"),
            interface("Internet", "8.8.8.8", "255.255.255.0"),
            interface("APIPA", "169.254.10.20", "255.255.0.0"),
        ]);

        assert_eq!(ips(&addresses), ["10.0.0.5", "172.20.10.2", "192.168.1.20"]);
    }

    #[test]
    fn apipa_is_only_a_fallback_when_no_normal_private_address_exists() {
        let addresses = lan_addresses(&[
            interface("Ethernet", "169.254.3.4", "255.255.0.0"),
            interface("Internet", "8.8.8.8", "255.255.255.0"),
        ]);
        assert_eq!(ips(&addresses), ["169.254.3.4"]);

        let none = lan_addresses(&[interface("Internet", "8.8.8.8", "255.255.255.0")]);
        assert!(none.is_empty());
    }

    #[test]
    fn virtual_vpn_and_container_adapters_are_not_offered() {
        for name in [
            "Tailscale",
            "WireGuard Tunnel",
            "vEthernet (WSL)",
            "Docker Desktop",
            "VMware Network Adapter VMnet8",
            "Hyper-V Virtual Ethernet Adapter",
            "OpenVPN TAP-Windows6",
        ] {
            let addresses = lan_addresses(&[interface(name, "192.168.1.9", "255.255.255.0")]);
            assert!(addresses.is_empty(), "{name} should be ignored");
            assert!(
                scan_networks(&[interface(name, "192.168.1.9", "255.255.255.0")]).is_empty(),
                "{name} should not be scanned"
            );
        }
    }

    #[test]
    fn multiple_candidates_are_deduplicated_and_sorted_so_the_user_can_choose() {
        let addresses = lan_addresses(&[
            interface("Wi-Fi", "192.168.1.20", "255.255.255.0"),
            interface("Ethernet", "192.168.1.20", "255.255.255.0"),
            interface("Wi-Fi", "192.168.1.3", "255.255.255.0"),
        ]);

        assert_eq!(ips(&addresses), ["192.168.1.3", "192.168.1.20"]);
        assert_eq!(addresses.len(), 2, "the dialog must ask which one to use");
    }

    #[test]
    fn loopback_and_public_addresses_are_never_scanned() {
        let networks = scan_networks(&[
            interface("Loopback", "127.0.0.1", "255.0.0.0"),
            interface("Internet", "8.8.8.8", "255.255.255.0"),
            interface("Public", "203.0.113.5", "255.255.255.0"),
        ]);
        assert!(networks.is_empty());
    }

    #[test]
    fn a_normal_private_network_is_scanned_as_a_bounded_slash_24() {
        let networks = scan_networks(&[interface("Wi-Fi", "192.168.178.39", "255.255.255.0")]);
        assert_eq!(networks.len(), 1);
        let hosts = &networks[0].hosts;
        assert_eq!(hosts.len(), 253);
        assert!(hosts.contains(&"192.168.178.1".parse().unwrap()));
        assert!(hosts.contains(&"192.168.178.254".parse().unwrap()));
        assert!(!hosts.contains(&"192.168.178.0".parse().unwrap()));
        assert!(!hosts.contains(&"192.168.178.255".parse().unwrap()));
        assert!(!hosts.contains(&"192.168.178.39".parse().unwrap()));
        assert!(hosts.len() <= MAX_SCAN_HOSTS);
    }

    #[test]
    fn a_wide_private_prefix_is_only_scanned_as_the_local_slash_24() {
        for (ip, mask) in [
            ("10.1.2.3", "255.0.0.0"),
            ("172.20.10.2", "255.240.0.0"),
            ("192.168.1.50", "255.255.0.0"),
        ] {
            let networks = scan_networks(&[interface("Ethernet", ip, mask)]);
            let hosts = all_hosts(&networks);
            assert_eq!(hosts.len(), 253, "{ip}/{mask}");
            assert!(
                hosts.iter().all(|host| {
                    let octets = host.octets();
                    let own = ip.parse::<Ipv4Addr>().unwrap().octets();
                    octets[0] == own[0] && octets[1] == own[1] && octets[2] == own[2]
                }),
                "{ip}/{mask} must not leave its /24"
            );
            assert!(hosts.len() <= MAX_SCAN_HOSTS);
        }
    }

    #[test]
    fn a_narrower_prefix_is_honoured_and_still_bounded() {
        let networks = scan_networks(&[interface("Wi-Fi", "192.168.1.130", "255.255.255.128")]);
        let hosts = &networks[0].hosts;
        assert_eq!(networks[0].prefix_len, 25);
        assert_eq!(hosts.len(), 125);
        assert_eq!(hosts.first(), Some(&"192.168.1.129".parse().unwrap()));
        assert_eq!(hosts.last(), Some(&"192.168.1.254".parse().unwrap()));
        assert!(hosts.len() <= MAX_SCAN_HOSTS);
    }

    #[test]
    fn duplicate_interfaces_share_one_bounded_host_list() {
        let networks = scan_networks(&[
            interface("Wi-Fi", "192.168.1.20", "255.255.255.0"),
            interface("Ethernet", "192.168.1.21", "255.255.255.0"),
        ]);
        assert_eq!(networks.len(), 1);
        let hosts = all_hosts(&networks);
        assert_eq!(hosts.len(), 252);
        assert!(!hosts.contains(&"192.168.1.20".parse().unwrap()));
        assert!(!hosts.contains(&"192.168.1.21".parse().unwrap()));
    }

    #[test]
    fn a_netmask_with_holes_is_not_trusted_as_a_prefix() {
        assert_eq!(
            prefix_from_netmask("255.255.255.0".parse().unwrap()),
            Some(24)
        );
        assert_eq!(
            prefix_from_netmask("255.255.255.128".parse().unwrap()),
            Some(25)
        );
        assert_eq!(prefix_from_netmask("255.0.255.0".parse().unwrap()), None);
        let networks = scan_networks(&[interface("Wi-Fi", "192.168.1.20", "255.0.255.0")]);
        assert_eq!(networks[0].prefix_len, 24);
        assert!(networks[0].hosts.len() <= MAX_SCAN_HOSTS);
    }
}
