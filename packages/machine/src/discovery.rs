//! Conservative discovery of FluidNC/GRBL controllers on the local network.
//!
//! Discovery is read-only. It only opens the two services MakerLaser already knows how to use:
//! the WebSocket/WebUI port (80) and the Telnet port (23). An open port alone is not enough: the
//! endpoint must answer a harmless GRBL status query (`?`) with a valid status report. No other
//! command is sent, and the probe connection is closed as soon as the identification is over.
//!
//! The caller supplies the bounded [`ScanNetwork`] lists from [`crate::lan`]. Probing runs on a
//! small fixed set of worker threads, so a /24 scan never creates hundreds of threads.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::grbl::Link;
use crate::lan::ScanNetwork;
use crate::net::{NetLink, NetProtocol};
use crate::status::{parse_status_line, MachineState};

/// FluidNC's WebUI/WebSocket service on the development machine.
pub const WEBSOCKET_DISCOVERY_PORT: u16 = 80;
/// FluidNC's raw TCP service.
pub const TELNET_DISCOVERY_PORT: u16 = 23;
/// At most this many host probes run at once.
pub const MAX_CONCURRENT_PROBES: usize = 24;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(250);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(700);
const IDENTIFY_TIMEOUT: Duration = Duration::from_millis(900);

/// One confirmed way to reach a controller. The normal connection settings use the same names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiscoveryTransport {
    pub protocol: NetProtocol,
    pub port: u16,
}

/// A controller that positively answered a GRBL status query.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiscoveredLaser {
    pub host: String,
    /// A generic description of the protocol that was confirmed, never a guessed model name.
    pub display_name: String,
    /// The recommended transport: WebSocket when the same host also answered on Telnet.
    pub protocol: NetProtocol,
    pub port: u16,
    /// The state in the harmless status report, when one was parsed.
    pub state: Option<MachineState>,
    /// Every confirmed transport for this host, primary first.
    pub transports: Vec<DiscoveryTransport>,
}

/// What the UI needs after a scan. `scanned` may be less than `total` when the user cancelled.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DiscoveryReport {
    pub lasers: Vec<DiscoveredLaser>,
    pub scanned: usize,
    pub total: usize,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Copy)]
struct DiscoveryConfig {
    websocket_port: u16,
    telnet_port: u16,
    connect_timeout: Duration,
    handshake_timeout: Duration,
    identify_timeout: Duration,
    max_concurrency: usize,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            websocket_port: WEBSOCKET_DISCOVERY_PORT,
            telnet_port: TELNET_DISCOVERY_PORT,
            connect_timeout: CONNECT_TIMEOUT,
            handshake_timeout: HANDSHAKE_TIMEOUT,
            identify_timeout: IDENTIFY_TIMEOUT,
            max_concurrency: MAX_CONCURRENT_PROBES,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Confirmed {
    transport: DiscoveryTransport,
    state: MachineState,
}

/// Probes every host in `networks`, storing at most one result per address and preferring
/// WebSocket when a host answers on both transports.
pub fn discover(
    networks: &[ScanNetwork],
    cancel: &AtomicBool,
    progress: impl Fn(usize, usize) + Sync,
) -> DiscoveryReport {
    discover_hosts_with(
        hosts_from_networks(networks),
        &DiscoveryConfig::default(),
        cancel,
        &progress,
        probe_host,
    )
}

fn hosts_from_networks(networks: &[ScanNetwork]) -> Vec<Ipv4Addr> {
    let mut seen = HashSet::new();
    networks
        .iter()
        .flat_map(|network| network.hosts.iter().copied())
        .filter(|host| seen.insert(*host))
        .collect()
}

fn discover_hosts_with<F>(
    hosts: Vec<Ipv4Addr>,
    config: &DiscoveryConfig,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
    probe: F,
) -> DiscoveryReport
where
    F: Fn(Ipv4Addr, &DiscoveryConfig, &AtomicBool) -> Vec<Confirmed> + Sync,
{
    let total = hosts.len();
    let results = Mutex::new(Vec::<(Ipv4Addr, Vec<Confirmed>)>::new());
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let workers = config.max_concurrency.max(1).min(total.max(1));

    if total > 0 {
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    let Some(host) = hosts.get(index).copied() else {
                        return;
                    };
                    let confirmed = if cancel.load(Ordering::Relaxed) {
                        Vec::new()
                    } else {
                        probe(host, config, cancel)
                    };
                    if !confirmed.is_empty() {
                        results
                            .lock()
                            .expect("discovery result lock poisoned")
                            .push((host, confirmed));
                    }
                    let checked = done.fetch_add(1, Ordering::SeqCst) + 1;
                    progress(checked, total);
                });
            }
        });
    }

    let mut per_host = results.into_inner().unwrap_or_default();
    per_host.sort_by_key(|(host, _)| u32::from(*host));
    let lasers = per_host
        .into_iter()
        .filter_map(|(host, confirmed)| merge_host(host, confirmed))
        .collect();
    let scanned = done.load(Ordering::SeqCst);

    DiscoveryReport {
        lasers,
        scanned,
        total,
        cancelled: cancel.load(Ordering::Relaxed),
    }
}

fn merge_host(host: Ipv4Addr, confirmed: Vec<Confirmed>) -> Option<DiscoveredLaser> {
    let primary = confirmed
        .iter()
        .find(|entry| entry.transport.protocol == NetProtocol::WebSocket)
        .or_else(|| confirmed.first())?;
    let mut transports: Vec<DiscoveryTransport> =
        confirmed.iter().map(|entry| entry.transport).collect();
    transports.sort_by_key(|transport| match transport.protocol {
        NetProtocol::WebSocket => 0,
        NetProtocol::Telnet => 1,
    });
    transports.dedup();
    Some(DiscoveredLaser {
        host: host.to_string(),
        display_name: "FluidNC / GRBL".to_string(),
        protocol: primary.transport.protocol,
        port: primary.transport.port,
        state: Some(primary.state),
        transports,
    })
}

fn probe_host(host: Ipv4Addr, config: &DiscoveryConfig, cancel: &AtomicBool) -> Vec<Confirmed> {
    let mut confirmed = Vec::new();
    for (protocol, port) in [
        (NetProtocol::WebSocket, config.websocket_port),
        (NetProtocol::Telnet, config.telnet_port),
    ] {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Some(result) = probe_endpoint(host, protocol, port, config, cancel) {
            confirmed.push(result);
        }
    }
    confirmed
}

fn probe_endpoint(
    host: Ipv4Addr,
    protocol: NetProtocol,
    port: u16,
    config: &DiscoveryConfig,
    cancel: &AtomicBool,
) -> Option<Confirmed> {
    let host = host.to_string();
    let mut link = NetLink::connect_with_timeouts(
        protocol,
        &host,
        port,
        config.connect_timeout,
        config.handshake_timeout,
    )
    .ok()?;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    // `?` is GRBL's real-time status query. It only reads the controller's state.
    link.send(b"?").ok()?;
    let deadline = Instant::now() + config.identify_timeout;
    let mut state = None;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        match link.read_line() {
            Ok(Some(line)) => {
                if let Some(status) = parse_status_line(&line) {
                    state = Some(status.state);
                    break;
                }
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }

    // Dropping the link closes the WebSocket/TCP connection; nothing is left connected.
    drop(link);
    state.map(|state| Confirmed {
        transport: DiscoveryTransport { protocol, port },
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{FrameDecoder, OP_BINARY, OP_CLOSE, OP_PING, OP_TEXT};
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;
    use std::thread;

    fn unused_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    fn header_end(bytes: &[u8]) -> Option<usize> {
        bytes.windows(4).position(|window| window == b"\r\n\r\n")
    }

    fn server_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode];
        if payload.len() < 126 {
            out.push(payload.len() as u8);
        } else {
            out.push(126);
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        out.extend_from_slice(payload);
        out
    }

    #[derive(Debug, Default)]
    struct Seen {
        handshake: String,
        payloads: Vec<Vec<u8>>,
        closed: bool,
    }

    /// A fake FluidNC WebSocket endpoint: accepts the standard MakerLaser handshake, answers one
    /// status query, then waits for the client to close.
    fn spawn_websocket_identifier() -> (u16, thread::JoinHandle<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 2048];
            while header_end(&raw).is_none() {
                let n = stream.read(&mut chunk).unwrap();
                assert!(n > 0, "client closed during the handshake");
                raw.extend_from_slice(&chunk[..n]);
            }
            let end = header_end(&raw).unwrap();
            let seen_handshake = String::from_utf8_lossy(&raw[..end]).to_string();
            stream
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: x\r\nSec-WebSocket-Protocol: arduino\r\n\r\n",
                )
                .unwrap();
            // A WebUI greeting and a ping are normal before GRBL output.
            stream
                .write_all(&server_frame(OP_TEXT, b"CURRENT_ID:0"))
                .unwrap();
            stream.write_all(&server_frame(OP_PING, b"hi")).unwrap();

            let mut decoder = FrameDecoder::default();
            let mut seen = Seen {
                handshake: seen_handshake,
                ..Seen::default()
            };
            loop {
                let n = match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => {
                        seen.closed = true;
                        break;
                    }
                    Ok(n) => n,
                };
                decoder.feed(&chunk[..n]);
                while let Some(frame) = decoder.next_frame().unwrap() {
                    match frame.opcode {
                        OP_TEXT | OP_BINARY => {
                            seen.payloads.push(frame.payload.clone());
                            if frame.payload == b"?" {
                                stream
                                    .write_all(&server_frame(
                                        OP_TEXT,
                                        b"<Idle|MPos:1.000,2.000,0.000>\r\n",
                                    ))
                                    .unwrap();
                            }
                        }
                        OP_PING => {
                            stream.write_all(&server_frame(OP_TEXT, b"pong")).unwrap();
                        }
                        OP_CLOSE => {
                            seen.closed = true;
                            let _ = stream.shutdown(Shutdown::Both);
                            return seen;
                        }
                        _ => {}
                    }
                }
            }
            seen
        });
        (port, handle)
    }

    /// A fake Telnet/GRBL endpoint. Records every byte so the test can prove only `?` was sent.
    fn spawn_telnet_identifier() -> (u16, thread::JoinHandle<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut seen = Seen::default();
            let mut chunk = [0u8; 64];
            loop {
                let n = match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => {
                        seen.closed = true;
                        break;
                    }
                    Ok(n) => n,
                };
                seen.payloads.push(chunk[..n].to_vec());
                if chunk[..n].contains(&b'?') {
                    stream
                        .write_all(b"<Idle|MPos:0.000,0.000,0.000>\r\n")
                        .unwrap();
                }
            }
            seen
        });
        (port, handle)
    }

    fn spawn_plain_http() -> (u16, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\n\r\nok",
                )
                .unwrap();
            let _ = stream.shutdown(Shutdown::Both);
        });
        (port, handle)
    }

    fn config(websocket_port: u16, telnet_port: u16) -> DiscoveryConfig {
        DiscoveryConfig {
            websocket_port,
            telnet_port,
            connect_timeout: Duration::from_millis(250),
            handshake_timeout: Duration::from_millis(700),
            identify_timeout: Duration::from_millis(700),
            max_concurrency: MAX_CONCURRENT_PROBES,
        }
    }

    #[test]
    fn the_default_ports_are_only_the_two_fluidsnc_services() {
        let default = DiscoveryConfig::default();
        assert_eq!(default.websocket_port, 80);
        assert_eq!(default.telnet_port, 23);
    }

    #[test]
    fn a_plain_open_http_port_is_not_a_laser() {
        let (port, server) = spawn_plain_http();
        let cancel = AtomicBool::new(false);
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config(port, unused_port()),
            &cancel,
            &|_, _| {},
            probe_host,
        );
        assert!(report.lasers.is_empty());
        assert_eq!(report.scanned, 1);
        server.join().unwrap();
    }

    #[test]
    fn a_compatible_websocket_endpoint_is_identified_and_then_closed() {
        let (port, server) = spawn_websocket_identifier();
        let cancel = AtomicBool::new(false);
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config(port, unused_port()),
            &cancel,
            &|_, _| {},
            probe_host,
        );
        assert_eq!(report.lasers.len(), 1);
        let laser = &report.lasers[0];
        assert_eq!(laser.host, "127.0.0.1");
        assert_eq!(laser.protocol, NetProtocol::WebSocket);
        assert_eq!(laser.port, port);
        assert_eq!(laser.state, Some(MachineState::Idle));
        assert_eq!(laser.transports.len(), 1);

        let seen = server.join().unwrap();
        assert!(seen.handshake.contains("Upgrade: websocket"));
        assert_eq!(
            seen.payloads
                .iter()
                .filter(|p| p.as_slice() == b"?")
                .count(),
            1
        );
        assert!(seen.closed, "the probe connection must be closed");
    }

    #[test]
    fn a_compatible_telnet_endpoint_is_identified_and_only_receives_a_status_query() {
        let (port, server) = spawn_telnet_identifier();
        let cancel = AtomicBool::new(false);
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config(unused_port(), port),
            &cancel,
            &|_, _| {},
            probe_host,
        );
        assert_eq!(report.lasers.len(), 1);
        let laser = &report.lasers[0];
        assert_eq!(laser.protocol, NetProtocol::Telnet);
        assert_eq!(laser.port, port);
        assert_eq!(laser.state, Some(MachineState::Idle));
        // A genuine Telnet endpoint must stay Telnet on the wire too.
        assert_eq!(serde_json::to_value(laser).unwrap()["protocol"], "telnet");

        let seen = server.join().unwrap();
        let sent: Vec<u8> = seen.payloads.concat();
        assert_eq!(sent, b"?", "identification must send only a status query");
        assert!(!sent.windows(2).any(|w| w == b"$H"));
        assert!(!sent.windows(2).any(|w| w == b"$X"));
        assert!(!sent.contains(&b'!'));
        assert!(!sent.contains(&b'~'));
        assert!(!sent.contains(&0x18));
        assert!(seen.closed, "the probe connection must be closed");
    }

    #[test]
    fn the_report_names_the_probed_protocols_the_way_the_connection_panel_expects() {
        // The hardware case: FluidNC's WebSocket on port 80 and its Telnet service on 23.
        // The WebSocket entry must never be labelled Telnet just because both are TCP.
        let (ws_port, ws_server) = spawn_websocket_identifier();
        let (telnet_port, telnet_server) = spawn_telnet_identifier();
        let cancel = AtomicBool::new(false);
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config(ws_port, telnet_port),
            &cancel,
            &|_, _| {},
            probe_host,
        );
        let laser = &report.lasers[0];
        let json = serde_json::to_value(laser).unwrap();
        assert_eq!(json["protocol"], "websocket");
        assert_eq!(json["port"], ws_port);
        assert_eq!(json["transports"][0]["protocol"], "websocket");
        assert_eq!(json["transports"][0]["port"], ws_port);
        assert_eq!(json["transports"][1]["protocol"], "telnet");
        assert_eq!(json["transports"][1]["port"], telnet_port);

        ws_server.join().unwrap();
        telnet_server.join().unwrap();
    }

    #[test]
    fn websocket_is_preferred_when_a_host_answers_on_both_transports() {
        let (ws_port, ws_server) = spawn_websocket_identifier();
        let (telnet_port, telnet_server) = spawn_telnet_identifier();
        let cancel = AtomicBool::new(false);
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config(ws_port, telnet_port),
            &cancel,
            &|_, _| {},
            probe_host,
        );
        assert_eq!(report.lasers.len(), 1, "one host is one laser");
        let laser = &report.lasers[0];
        assert_eq!(laser.protocol, NetProtocol::WebSocket);
        assert_eq!(laser.port, ws_port);
        assert_eq!(laser.transports.len(), 2);
        assert_eq!(laser.transports[0].protocol, NetProtocol::WebSocket);
        assert_eq!(laser.transports[1].protocol, NetProtocol::Telnet);
        assert_eq!(laser.transports[1].port, telnet_port);

        ws_server.join().unwrap();
        telnet_server.join().unwrap();
    }

    #[test]
    fn duplicate_addresses_are_probed_once() {
        let host = "192.168.1.39".parse().unwrap();
        let networks = vec![
            ScanNetwork {
                interface_name: "Wi-Fi".to_string(),
                interface_ip: "192.168.1.20".parse().unwrap(),
                prefix_len: 24,
                hosts: vec![host, "192.168.1.40".parse().unwrap()],
            },
            ScanNetwork {
                interface_name: "Ethernet".to_string(),
                interface_ip: "192.168.1.21".parse().unwrap(),
                prefix_len: 24,
                hosts: vec![host, "192.168.1.41".parse().unwrap()],
            },
        ];
        let expected: Vec<Ipv4Addr> = vec![
            "192.168.1.39".parse().unwrap(),
            "192.168.1.40".parse().unwrap(),
            "192.168.1.41".parse().unwrap(),
        ];
        assert_eq!(hosts_from_networks(&networks), expected);
    }

    #[test]
    fn concurrency_is_bounded() {
        let total = 96;
        let limit = 6;
        let hosts: Vec<Ipv4Addr> = (1..=total)
            .map(|last| Ipv4Addr::new(10, 0, 0, last as u8))
            .collect();
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let cancel = AtomicBool::new(false);
        let mut config = config(unused_port(), unused_port());
        config.max_concurrency = limit;

        let report = discover_hosts_with(hosts, &config, &cancel, &|_, _| {}, |_, _, _| {
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(15));
            active.fetch_sub(1, Ordering::SeqCst);
            Vec::new()
        });

        assert_eq!(report.scanned, total);
        assert_eq!(report.total, total);
        assert!(peak.load(Ordering::SeqCst) <= limit, "too many at once");
        assert!(
            peak.load(Ordering::SeqCst) > 1,
            "probes should run in parallel"
        );
    }

    #[test]
    fn cancellation_stops_scheduling_new_probes() {
        let total = 64;
        let hosts: Vec<Ipv4Addr> = (1..=total)
            .map(|last| Ipv4Addr::new(10, 0, 1, last as u8))
            .collect();
        let calls = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let mut config = config(unused_port(), unused_port());
        config.max_concurrency = 4;

        let report = discover_hosts_with(hosts, &config, &cancel, &|_, _| {}, |_, _, _| {
            if calls.fetch_add(1, Ordering::SeqCst) + 1 >= 8 {
                cancel.store(true, Ordering::SeqCst);
            }
            thread::sleep(Duration::from_millis(10));
            Vec::new()
        });

        assert!(report.cancelled);
        assert!(calls.load(Ordering::SeqCst) < total);
        assert!(report.scanned < report.total);
    }

    #[test]
    fn a_silent_endpoint_times_out_without_blocking_the_scan() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let held = listener.accept().unwrap();
            thread::sleep(Duration::from_millis(700));
            drop(held);
        });

        let cancel = AtomicBool::new(false);
        let mut config = config(port, unused_port());
        config.identify_timeout = Duration::from_millis(100);
        let start = Instant::now();
        let report = discover_hosts_with(
            vec!["127.0.0.1".parse().unwrap()],
            &config,
            &cancel,
            &|_, _| {},
            probe_host,
        );
        assert!(report.lasers.is_empty());
        assert!(start.elapsed() < Duration::from_secs(3));
        handle.join().unwrap();
    }
}
