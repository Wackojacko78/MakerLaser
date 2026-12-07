//! Explicit, user-started discovery of FluidNC/GRBL lasers on the local network.
//!
//! This is deliberately separate from machine control and from the Send to Laser API. It refuses
//! to run while a machine is connected, so a discovery probe can never compete with an active
//! FluidNC client. Discovery sends only a harmless GRBL status query (`?`).

use makerlaser_machine::{collect_scan_networks, discover, DiscoveryReport, ScanNetwork};
use serde::Serialize;
use tauri::{Emitter, State};

use crate::state::{AppState, DiscoveryScan};

#[derive(Debug, Clone, Serialize)]
struct DiscoveryProgress {
    done: usize,
    total: usize,
}

/// Discovery is disabled while a machine is connected: a probe must never compete with a live
/// connection or job. FluidNC's client limit varies by version and configuration, so MakerLaser
/// does not assume a second WebSocket client is safe.
pub(crate) fn discovery_blocker(state: &AppState) -> Result<(), String> {
    if state.job_running.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("A job is running. Finish or stop it before searching for lasers.".to_string());
    }
    let controller = state.controller()?;
    if controller.is_connected() {
        return Err(
            "Disconnect from the laser before searching the network, so the search cannot compete with the active connection."
                .to_string(),
        );
    }
    Ok(())
}

fn discovery_networks(state: &AppState) -> Result<Vec<ScanNetwork>, String> {
    discovery_blocker(state)?;
    collect_scan_networks()
}

/// Claims the single scan slot, then runs the checks that need the machine to be idle.
///
/// The slot is claimed *before* those checks (and before the slow adapter enumeration) so a
/// concurrent `machine_connect` sees an active search and refuses. If discovery is refused, the
/// slot is released again; a refused search must not block connecting.
fn begin_discovery_scan(state: &AppState) -> Result<(DiscoveryScan, Vec<ScanNetwork>), String> {
    let scan = state.begin_discovery()?;
    match discovery_networks(state) {
        Ok(networks) => Ok((scan, networks)),
        Err(error) => {
            state.finish_discovery(scan.id);
            Err(error)
        }
    }
}

/// Scans the computer's bounded private IPv4 networks for controllers that answer a GRBL status
/// query. The command returns when the scan finishes; `machine_discovery_cancel` stops it early.
#[tauri::command(async)]
pub async fn machine_discover(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<DiscoveryReport, String> {
    let (scan, networks) = begin_discovery_scan(&state)?;
    let id = scan.id;
    let cancel = scan.cancel.clone();
    let progress_app = app.clone();

    let outcome = tauri::async_runtime::spawn_blocking(move || {
        discover(&networks, &cancel, |done, total| {
            let _ = progress_app.emit(
                "laser-discovery-progress",
                DiscoveryProgress { done, total },
            );
        })
    })
    .await;

    state.finish_discovery(id);
    outcome.map_err(|error| format!("Network discovery failed: {error}"))
}

/// Stops scheduling new discovery probes. Probes already in flight finish within their short
/// timeout, and the saved machine connection is never changed.
#[tauri::command(async)]
pub fn machine_discovery_cancel(state: State<'_, AppState>) -> Result<(), String> {
    state.cancel_discovery();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::machine_cmds::connect_machine;

    #[test]
    fn discovery_is_allowed_when_no_machine_is_connected() {
        let state = AppState::default();
        assert!(discovery_blocker(&state).is_ok());
    }

    #[test]
    fn discovery_is_refused_while_a_machine_is_connected() {
        let state = AppState::default();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        let error = discovery_blocker(&state).unwrap_err();
        assert!(error.contains("Disconnect"), "{error}");
    }

    #[test]
    fn a_refused_discovery_scan_releases_the_scan_slot() {
        let state = AppState::default();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        let error = begin_discovery_scan(&state).unwrap_err();
        assert!(error.contains("Disconnect"), "{error}");
        assert!(
            !state.discovery_active(),
            "a refused search must not keep connecting blocked"
        );
    }

    #[test]
    fn connecting_is_refused_while_a_discovery_scan_is_recorded() {
        let state = AppState::default();
        let scan = state.begin_discovery().unwrap();
        let error = connect_machine(&state, String::new(), 115_200, true).unwrap_err();
        assert!(error.contains("network search"), "{error}");
        state.finish_discovery(scan.id);
        connect_machine(&state, String::new(), 115_200, true).unwrap();
    }
}
