//! Desktop-only pairing information for the Send to Laser phone remote.
//!
//! The token never travels over the HTTP API. The desktop asks this Tauri command for the
//! current token and a conservative list of private LAN addresses, turns one of them into a
//! QR code, and the phone reads the token from the URL fragment.

use serde::Serialize;
use tauri::{Manager, State};

use makerlaser_machine::lan::{collect_lan_addresses, LanAddress};

use crate::state::{lock, AppState};

use super::server::SEND_API_PORT;
use super::ApiServer;

/// What the desktop pairing dialog needs. This is returned by a Tauri command, never by HTTP.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PairingInfo {
    pub token: String,
    pub port: u16,
    pub addresses: Vec<LanAddress>,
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
