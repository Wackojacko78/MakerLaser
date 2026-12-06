//! Desktop-only pairing information for the Send to Laser phone remote.
//!
//! The token never travels over the HTTP API. The desktop asks this Tauri command for the
//! current token and a conservative list of private LAN addresses, turns one of them into a
//! QR code, and the phone reads the token from the URL fragment.

use std::net::{IpAddr, Ipv4Addr};

use serde::Serialize;
use tauri::{Manager, State};

use crate::state::{lock, AppState};

use super::server::SEND_API_PORT;
use super::ApiServer;

/// One address the desktop may put in the phone URL. `name` is only a hint for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct LanAddress {
    pub ip: String,
    pub name: String,
}

/// What the desktop pairing dialog needs. This is returned by a Tauri command, never by HTTP.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PairingInfo {
    pub token: String,
    pub port: u16,
    pub addresses: Vec<LanAddress>,
}

#[derive(Debug, Clone)]
struct InterfaceAddress {
    name: String,
    ip: IpAddr,
}

/// Adapter names that reliably identify a virtual, VPN, container or loopback adapter.
///
/// This is intentionally conservative: a real Wi-Fi or Ethernet adapter with an ordinary name
/// is kept. A private address on an identifiable virtual adapter is not offered because the
/// phone on the home Wi-Fi usually cannot reach it.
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

fn is_virtual_adapter(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VIRTUAL_ADAPTER_HINTS
        .iter()
        .any(|hint| lower.contains(hint))
}

/// Picks candidate LAN addresses without guessing.
///
/// Normal private IPv4 addresses (10/8, 172.16/12, 192.168/16) are preferred. APIPA
/// (169.254/16) is used only when no normal private address exists, as a last resort. Public,
/// loopback and unspecified addresses are never returned. Multiple candidates are returned so
/// the desktop can ask the user which one the phone should use.
fn lan_addresses(interfaces: &[InterfaceAddress]) -> Vec<LanAddress> {
    let mut normal = Vec::new();
    let mut link_local = Vec::new();

    for interface in interfaces {
        if is_virtual_adapter(&interface.name) {
            continue;
        }
        let IpAddr::V4(ip) = interface.ip else {
            continue;
        };
        if ip.is_loopback() || ip.is_unspecified() {
            continue;
        }
        let entry = LanAddress {
            ip: ip.to_string(),
            name: interface.name.clone(),
        };
        if ip.is_private() {
            normal.push((ip, entry));
        } else if ip.is_link_local() {
            link_local.push((ip, entry));
        }
    }

    let mut chosen = if normal.is_empty() {
        link_local
    } else {
        normal
    };
    chosen.sort_by_key(|(ip, _): &(Ipv4Addr, LanAddress)| u32::from(*ip));
    chosen.dedup_by(|(_, a), (_, b)| a.ip == b.ip);
    chosen.into_iter().map(|(_, entry)| entry).collect()
}

fn collect_lan_addresses() -> Result<Vec<LanAddress>, String> {
    let interfaces = if_addrs::get_if_addrs().map_err(|error| {
        format!("Could not inspect this computer's network interfaces: {error}")
    })?;
    let mapped: Vec<InterfaceAddress> = interfaces
        .into_iter()
        .map(|interface| {
            let ip = interface.ip();
            InterfaceAddress {
                name: interface.name,
                ip,
            }
        })
        .collect();
    Ok(lan_addresses(&mapped))
}

/// The token for the session that is currently prepared, or a clear error when there is none.
fn current_token(state: &AppState) -> Result<String, String> {
    let prepared = lock(&state.prepared)?;
    if prepared.is_none() {
        return Err("Prepare a job before pairing a phone.".to_string());
    }
    let session = lock(&state.send_session)?;
    let session = session
        .as_ref()
        .ok_or_else(|| "Prepare a job before pairing a phone.".to_string())?;
    Ok(session.token.clone())
}

/// Returns the current Send to Laser token and the private LAN addresses that may reach it.
///
/// This is a Tauri command for the desktop only. It is never exposed by the local HTTP API.
#[tauri::command(async)]
pub fn send_pairing(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<PairingInfo, String> {
    if app.try_state::<ApiServer>().is_none() {
        return Err(
            "The Send to Laser server is not running. Restart MakerLaser and try again."
                .to_string(),
        );
    }
    let token = current_token(&state)?;
    let addresses = collect_lan_addresses()?;
    Ok(PairingInfo {
        token,
        port: SEND_API_PORT,
        addresses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepared::prepare_current_job;
    use crate::state::install_test_job;
    use makerlaser_common::project::StartFrom;

    fn interface(name: &str, ip: &str) -> InterfaceAddress {
        InterfaceAddress {
            name: name.to_string(),
            ip: ip.parse().unwrap(),
        }
    }

    fn ips(addresses: &[LanAddress]) -> Vec<&str> {
        addresses
            .iter()
            .map(|address| address.ip.as_str())
            .collect()
    }

    #[test]
    fn normal_private_addresses_are_preferred_and_public_addresses_are_ignored() {
        let addresses = lan_addresses(&[
            interface("Ethernet", "192.168.1.20"),
            interface("Wi-Fi", "10.0.0.5"),
            interface("Office", "172.20.10.2"),
            interface("Loopback", "127.0.0.1"),
            interface("Internet", "8.8.8.8"),
            interface("APIPA", "169.254.10.20"),
        ]);

        assert_eq!(ips(&addresses), ["10.0.0.5", "172.20.10.2", "192.168.1.20"]);
    }

    #[test]
    fn apipa_is_only_a_fallback_when_no_normal_private_address_exists() {
        let addresses = lan_addresses(&[
            interface("Ethernet", "169.254.3.4"),
            interface("Internet", "8.8.8.8"),
        ]);
        assert_eq!(ips(&addresses), ["169.254.3.4"]);

        let none = lan_addresses(&[interface("Internet", "8.8.8.8")]);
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
            let addresses = lan_addresses(&[interface(name, "192.168.1.9")]);
            assert!(addresses.is_empty(), "{name} should be ignored");
        }
    }

    #[test]
    fn multiple_candidates_are_deduplicated_and_sorted_so_the_user_can_choose() {
        let addresses = lan_addresses(&[
            interface("Wi-Fi", "192.168.1.20"),
            interface("Ethernet", "192.168.1.20"),
            interface("Wi-Fi", "192.168.1.3"),
        ]);

        assert_eq!(ips(&addresses), ["192.168.1.3", "192.168.1.20"]);
        assert_eq!(addresses.len(), 2, "the dialog must ask which one to use");
    }

    #[test]
    fn pairing_needs_a_prepared_job_and_returns_its_current_token() {
        let state = AppState::default();
        assert!(current_token(&state).is_err());

        install_test_job(&state, StartFrom::Absolute);
        prepare_current_job(&state).unwrap();

        let token = current_token(&state).unwrap();
        assert!(!token.is_empty());
        assert_eq!(
            token,
            state.send_session.lock().unwrap().as_ref().unwrap().token
        );
    }
}
