use std::io::Read;
use std::sync::Arc;
use std::thread;

use tauri::{AppHandle, Manager};
use tiny_http::{Header, Request, Response, Server, StatusCode};

use crate::state::AppState;

use super::auth::is_lan_peer;
use super::protocol::{ApiRequest, ApiResponse, MAX_BODY_BYTES};
use super::router::handle_request;

/// The API uses a fixed port so the QR code can point at a stable address.
pub(crate) const SEND_API_PORT: u16 = 39271;
pub(crate) const SEND_API_ADDR: &str = "0.0.0.0:39271";

pub(crate) struct ApiServer {
    server: Arc<Server>,
}

impl ApiServer {
    pub(crate) fn stop(&self) {
        self.server.unblock();
    }
}

pub(crate) fn start(app: AppHandle) -> Result<ApiServer, String> {
    let server = Arc::new(Server::http(SEND_API_ADDR).map_err(|e| e.to_string())?);
    let worker = server.clone();
    thread::Builder::new()
        .name("makerlaser-send-api".to_string())
        .spawn(move || {
            log::info!("Send to Laser API listening on {SEND_API_ADDR}");
            for request in worker.incoming_requests() {
                let app = app.clone();
                let spawned = thread::Builder::new()
                    .name("makerlaser-send-request".to_string())
                    .spawn(move || serve(app, request));
                if let Err(error) = spawned {
                    log::warn!("Send to Laser request thread could not start: {error}");
                }
            }
            log::info!("Send to Laser API stopped");
        })
        .map_err(|e| e.to_string())?;
    Ok(ApiServer { server })
}

fn serve(app: AppHandle, mut request: Request) {
    let Some(peer) = request.remote_addr().map(|address| address.ip()) else {
        respond(
            request,
            ApiResponse::error(403, "forbidden", "The client address is not available."),
        );
        return;
    };
    if !is_lan_peer(peer) {
        respond(
            request,
            ApiResponse::error(
                403,
                "forbidden",
                "The Send to Laser API is only available on the local network.",
            ),
        );
        return;
    }
    if request
        .body_length()
        .is_some_and(|length| length > MAX_BODY_BYTES)
    {
        respond(
            request,
            ApiResponse::error(413, "payload_too_large", "The request body is too large."),
        );
        return;
    }

    let mut body = Vec::new();
    if request
        .as_reader()
        .take(MAX_BODY_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .is_err()
    {
        respond(
            request,
            ApiResponse::error(400, "bad_request", "The request body could not be read."),
        );
        return;
    }
    if body.len() > MAX_BODY_BYTES {
        respond(
            request,
            ApiResponse::error(413, "payload_too_large", "The request body is too large."),
        );
        return;
    }

    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|header| {
            (
                header.field.as_str().as_str().to_string(),
                header.value.as_str().to_string(),
            )
        })
        .collect();
    let api_request = ApiRequest {
        method: request.method().as_str(),
        url: request.url(),
        headers: &headers,
        body: &body,
        peer,
    };
    let state = app.state::<AppState>();
    let response = handle_request(&api_request, state.inner(), Some(&app));
    respond(request, response);
}

fn respond(request: Request, response: ApiResponse) {
    let mut tiny = Response::from_data(response.body).with_status_code(StatusCode(response.status));
    for (name, value) in response.headers {
        if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            tiny = tiny.with_header(header);
        }
    }
    if let Err(error) = request.respond(tiny) {
        log::warn!("Send to Laser response could not be sent: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_port_matches_the_bind_address() {
        assert_eq!(SEND_API_ADDR, format!("0.0.0.0:{SEND_API_PORT}"));
    }
}
