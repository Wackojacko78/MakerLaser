use std::sync::atomic::Ordering;
use std::sync::TryLockError;

use uuid::Uuid;

use makerlaser_machine::MachineState;

use crate::commands::machine_cmds::{
    jog_machine_with, prepared_frame_plan, prepared_start_plan, run_frame, run_prepared_job,
    stop_machine, unlock_machine, validate_jog_values, UnlockReport,
};
use crate::placement::frame_laser_s;
use crate::prepared::PreparedJob;
use crate::state::{lock, AppState};

use super::auth::{is_lan_peer, secure_eq, token_from_headers};
use super::protocol::{
    ApiRequest, ApiResponse, FrameRequest, JobResponse, JogRequest, StatusResponse, UnlockOutcome,
    UnlockResponse, MAX_BODY_BYTES,
};

#[derive(Debug, Clone, Copy)]
enum Route {
    Job,
    Status,
    Jog,
    Frame,
    Start,
    Stop,
    Unlock,
}

struct Authenticated {
    prepared_id: Uuid,
    /// The desktop's framing power for this Send session.
    frame_laser_percent: f64,
}

pub(crate) fn handle_request(
    request: &ApiRequest<'_>,
    state: &AppState,
    app: Option<&tauri::AppHandle>,
) -> ApiResponse {
    if !is_lan_peer(request.peer) {
        return ApiResponse::error(
            403,
            "forbidden",
            "The Send to Laser API is only available on the local network.",
        );
    }
    if request.body.len() > MAX_BODY_BYTES {
        return ApiResponse::error(413, "payload_too_large", "The request body is too large.");
    }

    let path = request.url.split('?').next().unwrap_or(request.url);
    if let Some(response) = super::remote::static_response(request.method, path) {
        return response;
    }
    let route = match route_for(request.method, path) {
        Ok(route) => route,
        Err(response) => return response,
    };
    let authenticated = match authenticate(request, state) {
        Ok(authenticated) => authenticated,
        Err(response) => return response,
    };

    match route {
        Route::Job => job_response(request, state, &authenticated),
        Route::Status => status_response(request, state),
        Route::Jog => jog(request, state, &authenticated),
        Route::Frame => frame(request, state, &authenticated),
        Route::Start => start(state, &authenticated, app),
        Route::Stop => stop(request, state),
        Route::Unlock => unlock(request, state),
    }
}

fn route_for(method: &str, path: &str) -> Result<Route, ApiResponse> {
    let route = match (method, path) {
        ("GET", "/api/job") => Route::Job,
        ("GET", "/api/status") => Route::Status,
        ("POST", "/api/jog") => Route::Jog,
        ("POST", "/api/frame") => Route::Frame,
        ("POST", "/api/start") => Route::Start,
        ("POST", "/api/stop") => Route::Stop,
        ("POST", "/api/unlock") => Route::Unlock,
        _ => {
            return if let Some(allow) = allowed_method(path) {
                Err(ApiResponse::method_not_allowed(allow))
            } else {
                Err(ApiResponse::error(
                    404,
                    "not_found",
                    "No such Send to Laser endpoint.",
                ))
            }
        }
    };
    Ok(route)
}

fn allowed_method(path: &str) -> Option<&'static str> {
    match path {
        "/api/job" | "/api/status" => Some("GET"),
        "/api/jog" | "/api/frame" | "/api/start" | "/api/stop" | "/api/unlock" => Some("POST"),
        _ => None,
    }
}

fn authenticate(request: &ApiRequest<'_>, state: &AppState) -> Result<Authenticated, ApiResponse> {
    let supplied = token_from_headers(request.headers).ok_or_else(|| {
        ApiResponse::error(
            401,
            "unauthorized",
            "A Send to Laser access token is required.",
        )
    })?;
    let session = lock(&state.send_session)
        .map_err(internal)?
        .clone()
        .ok_or_else(|| {
            ApiResponse::error(401, "unauthorized", "No Send to Laser session is active.")
        })?;
    if !secure_eq(supplied, &session.token) {
        return Err(ApiResponse::error(
            401,
            "unauthorized",
            "The Send to Laser access token is not valid.",
        ));
    }
    Ok(Authenticated {
        prepared_id: session.prepared_id,
        frame_laser_percent: session.frame_laser_percent,
    })
}

fn require_prepared(
    state: &AppState,
    authenticated: &Authenticated,
) -> Result<PreparedJob, ApiResponse> {
    let prepared = lock(&state.prepared).map_err(internal)?;
    let prepared = prepared.as_ref().ok_or_else(|| {
        ApiResponse::error(
            409,
            "no_prepared_job",
            "There is no prepared job for Send to Laser.",
        )
    })?;
    if prepared.id() != authenticated.prepared_id {
        return Err(ApiResponse::error(
            401,
            "unauthorized",
            "The Send to Laser session is no longer current.",
        ));
    }
    Ok(prepared.clone())
}

fn job_response(
    request: &ApiRequest<'_>,
    state: &AppState,
    authenticated: &Authenticated,
) -> ApiResponse {
    if !request.body.is_empty() {
        return unexpected_body();
    }
    let prepared = match require_prepared(state, authenticated) {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    let live = match live_state(state) {
        Ok(live) => live,
        Err(response) => return response,
    };
    let user_origin_ready = if prepared.start_from().uses_user_origin() {
        match lock(&state.user_origin) {
            Ok(origin) => origin.is_some(),
            Err(_) => return internal(()),
        }
    } else {
        true
    };
    let available = live.connected && !live.busy && !live.job_running;
    let safe = prepared.safety().is_safe_to_run();
    ApiResponse::json(
        200,
        &JobResponse {
            job: prepared.manifest(),
            connected: live.connected,
            busy: live.busy,
            job_running: live.job_running,
            can_frame: available,
            can_jog: available,
            can_start: available && safe && user_origin_ready,
            frame_laser_percent: authenticated.frame_laser_percent,
        },
    )
}

fn status_response(request: &ApiRequest<'_>, state: &AppState) -> ApiResponse {
    if !request.body.is_empty() {
        return unexpected_body();
    }
    let live = match live_state(state) {
        Ok(live) => live,
        Err(response) => return response,
    };
    let machine = if live.busy {
        None
    } else {
        match state.controller.try_lock() {
            Ok(mut controller) if controller.is_connected() => controller.query_status().ok(),
            Ok(_) | Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Poisoned(_)) => return internal(()),
        }
    };
    log::debug!(
        "phone status: connected={} busy={} job_running={} machine={:?}",
        live.connected,
        live.busy,
        live.job_running,
        machine.as_ref().map(|status| status.state)
    );
    ApiResponse::json(
        200,
        &StatusResponse {
            connected: live.connected,
            busy: live.busy,
            job_running: live.job_running,
            machine,
        },
    )
}

fn jog(request: &ApiRequest<'_>, state: &AppState, authenticated: &Authenticated) -> ApiResponse {
    let prepared = match require_prepared(state, authenticated) {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    if state.job_running.load(Ordering::SeqCst) {
        return busy();
    }
    if request.body.is_empty() {
        return bad_request("A JSON jog request is required.");
    }
    if !is_json_content_type(request.headers) {
        return bad_request("The jog request must be JSON.");
    }
    let jog: JogRequest = match serde_json::from_slice(request.body) {
        Ok(jog) => jog,
        Err(_) => return bad_request("The jog request is malformed."),
    };
    if let Err(message) = validate_jog_values(jog.dx, jog.dy, jog.feed) {
        return ApiResponse::error(400, "invalid_jog", message);
    }
    match jog_machine_with(state, prepared.machine(), jog.dx, jog.dy, jog.feed) {
        Ok(()) => ApiResponse::ok(),
        Err(message) => machine_failure(message),
    }
}

fn frame(request: &ApiRequest<'_>, state: &AppState, authenticated: &Authenticated) -> ApiResponse {
    // An empty body is the ordinary, laser-off frame. A body may only ask for the laser at the
    // power the desktop paired; it can never contain an S value or a power percentage.
    let laser = if request.body.is_empty() {
        false
    } else {
        if !is_json_content_type(request.headers) {
            return bad_request("The frame request must be JSON.");
        }
        match serde_json::from_slice::<FrameRequest>(request.body) {
            Ok(body) => body.laser,
            Err(_) => return bad_request("The frame request is malformed."),
        }
    };
    let prepared = match require_prepared(state, authenticated) {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    if state.job_running.load(Ordering::SeqCst) {
        return busy();
    }
    let plan = match prepared_frame_plan(state, &prepared) {
        Ok(plan) => plan,
        Err(message) => return ApiResponse::error(409, "not_frameable", message),
    };
    let laser_s = if laser {
        match frame_laser_s(
            authenticated.frame_laser_percent,
            prepared.machine().max_spindle_value,
        ) {
            Ok(s) => Some(s),
            Err(message) => return ApiResponse::error(409, "not_frameable", message),
        }
    } else {
        None
    };
    match run_frame(
        state,
        plan.min,
        plan.max,
        plan.feed_mm_min,
        plan.relative,
        laser_s,
    ) {
        Ok(()) => ApiResponse::ok(),
        Err(message) => machine_failure(message),
    }
}

fn start(
    state: &AppState,
    authenticated: &Authenticated,
    app: Option<&tauri::AppHandle>,
) -> ApiResponse {
    let prepared = match require_prepared(state, authenticated) {
        Ok(prepared) => prepared,
        Err(response) => return response,
    };
    if state.job_running.load(Ordering::SeqCst) {
        return busy();
    }
    if let Err(message) = prepared_start_plan(state, &prepared) {
        return ApiResponse::error(409, "not_startable", message);
    }
    match run_prepared_job(state, &prepared, app.cloned()) {
        Ok(()) => ApiResponse::ok(),
        Err(message) => machine_failure(message),
    }
}

fn stop(request: &ApiRequest<'_>, state: &AppState) -> ApiResponse {
    if !request.body.is_empty() {
        return unexpected_body();
    }
    match stop_machine(state) {
        Ok(()) => ApiResponse::ok(),
        Err(message) => machine_failure(message),
    }
}

/// Clears an alarm lock. Like Stop and Status this needs no prepared job, so a phone can
/// still recover the machine after the desktop moved on to another project.
fn unlock(request: &ApiRequest<'_>, state: &AppState) -> ApiResponse {
    if !request.body.is_empty() {
        return unexpected_body();
    }
    if state.job_running.load(Ordering::SeqCst) {
        return busy();
    }
    match unlock_machine(state) {
        Ok(report) => unlock_response(report),
        Err(message) => unlock_failure(message),
    }
}

/// Turns the state read back after `$X` into an honest answer. A successful HTTP request
/// alone is never treated as proof that the machine is unlocked.
fn unlock_response(report: UnlockReport) -> ApiResponse {
    match report.state {
        Some(MachineState::Alarm) => ApiResponse::error(
            409,
            "machine_locked",
            "The machine is still in Alarm after Unlock. Check for a triggered limit switch, a blocked axis or another alarm cause, then try again.",
        ),
        Some(MachineState::Idle) => ApiResponse::json(
            200,
            &UnlockResponse {
                ok: true,
                outcome: UnlockOutcome::Unlocked,
                machine_state: Some(MachineState::Idle),
                message: "The machine is unlocked. Check the head position before framing or starting.".to_string(),
            },
        ),
        Some(other) => ApiResponse::json(
            200,
            &UnlockResponse {
                ok: true,
                outcome: UnlockOutcome::NotReady,
                machine_state: Some(other),
                message: format!(
                    "Unlock was accepted, but the machine reports {}. Resolve that before starting.",
                    format!("{other:?}").to_uppercase()
                ),
            },
        ),
        None => ApiResponse::json(
            200,
            &UnlockResponse {
                ok: true,
                outcome: UnlockOutcome::Sent,
                machine_state: None,
                message: "Unlock sent, but the machine state could not be read. Check the machine display before starting.".to_string(),
            },
        ),
    }
}

/// Unlock-specific errors keep the reason visible instead of collapsing everything into a
/// generic machine error: a controller that stays alarmed is "locked", a lost reply is a
/// timeout that may still have reached the machine.
fn unlock_failure(message: String) -> ApiResponse {
    let lower = message.to_ascii_lowercase();
    if lower.contains("alarm") {
        ApiResponse::error(
            409,
            "machine_locked",
            format!("{message} Check the machine, then try Unlock again."),
        )
    } else if lower.contains("timed out") {
        ApiResponse::error(
            409,
            "machine_timeout",
            format!(
                "{message}. The command may have been sent; check the machine before trying again."
            ),
        )
    } else {
        machine_failure(message)
    }
}

struct LiveState {
    connected: bool,
    busy: bool,
    job_running: bool,
}

fn live_state(state: &AppState) -> Result<LiveState, ApiResponse> {
    let job_running = state.job_running.load(Ordering::SeqCst);
    match state.controller.try_lock() {
        Ok(controller) => Ok(LiveState {
            connected: controller.is_connected(),
            busy: false,
            job_running,
        }),
        Err(TryLockError::WouldBlock) => {
            let connected = lock(&state.realtime).map_err(internal)?.is_some();
            Ok(LiveState {
                connected,
                busy: true,
                job_running,
            })
        }
        Err(TryLockError::Poisoned(_)) => Err(internal(())),
    }
}

fn is_json_content_type(headers: &[(String, String)]) -> bool {
    headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("content-type")
            && value
                .split(';')
                .next()
                .map(|value| value.trim().eq_ignore_ascii_case("application/json"))
                .unwrap_or(false)
    })
}

fn unexpected_body() -> ApiResponse {
    bad_request("This endpoint does not accept a request body.")
}

fn bad_request(message: &str) -> ApiResponse {
    ApiResponse::error(400, "bad_request", message)
}

fn busy() -> ApiResponse {
    ApiResponse::error(409, "busy", "A job is already running.")
}

fn internal<T>(_value: T) -> ApiResponse {
    ApiResponse::error(500, "internal", "An internal error occurred.")
}

fn machine_failure(message: String) -> ApiResponse {
    let lower = message.to_ascii_lowercase();
    if lower.contains("busy") || lower.contains("already running") {
        ApiResponse::error(409, "busy", message)
    } else if lower.contains("no machine")
        || lower.contains("not connected")
        || lower.contains("connection was lost")
    {
        ApiResponse::error(409, "machine_disconnected", message)
    } else if lower.contains("poisoned") || lower.contains("internal state") {
        ApiResponse::error(500, "internal", "An internal error occurred.")
    } else {
        ApiResponse::error(409, "machine_error", message)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    use makerlaser_common::project::StartFrom;
    use serde_json::Value;
    use uuid::Uuid;

    use super::*;
    use crate::commands::machine_cmds::connect_machine;
    use crate::prepared::prepare_current_job;
    use crate::state::install_test_job;

    const PEER: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    fn prepared_state() -> (AppState, String) {
        let state = AppState::default();
        install_test_job(&state, StartFrom::Absolute);
        prepare_current_job(&state).unwrap();
        let token = state
            .send_session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .token
            .clone();
        (state, token)
    }

    fn call(
        state: &AppState,
        method: &str,
        url: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        body: &[u8],
    ) -> ApiResponse {
        call_from(state, method, url, token, content_type, body, PEER)
    }

    fn call_from(
        state: &AppState,
        method: &str,
        url: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        body: &[u8],
        peer: IpAddr,
    ) -> ApiResponse {
        let mut headers = Vec::new();
        if let Some(token) = token {
            headers.push(("Authorization".to_string(), format!("Bearer {token}")));
        }
        if let Some(content_type) = content_type {
            headers.push(("Content-Type".to_string(), content_type.to_string()));
        }
        let request = ApiRequest {
            method,
            url,
            headers: &headers,
            body,
            peer,
        };
        handle_request(&request, state, None)
    }

    fn json(response: &ApiResponse) -> Value {
        serde_json::from_slice(&response.body).unwrap()
    }

    #[test]
    fn auth_is_required_and_checked() {
        let (state, token) = prepared_state();

        let missing = call(&state, "GET", "/api/job", None, None, b"");
        assert_eq!(missing.status, 401);
        assert_eq!(missing.header("Cache-Control"), Some("no-store"));

        let wrong = call(&state, "GET", "/api/job", Some("wrong"), None, b"");
        assert_eq!(wrong.status, 401);

        let accepted = call(&state, "GET", "/api/job", Some(&token), None, b"");
        assert_eq!(accepted.status, 200);
        assert_eq!(accepted.header("Cache-Control"), Some("no-store"));
    }

    #[test]
    fn a_public_peer_is_rejected_even_with_the_token() {
        let (state, token) = prepared_state();
        let response = call_from(
            &state,
            "GET",
            "/api/job",
            Some(&token),
            None,
            b"",
            "8.8.8.8".parse().unwrap(),
        );
        assert_eq!(response.status, 403);
    }

    fn has_cors_header(response: &ApiResponse) -> bool {
        response
            .headers
            .iter()
            .any(|(name, _)| name.to_ascii_lowercase().starts_with("access-control-"))
    }

    #[test]
    fn cross_origin_browser_access_is_not_enabled() {
        let (state, token) = prepared_state();

        // A page on another origin must not be able to read a successful or failed response.
        for response in [
            call(&state, "GET", "/api/job", Some(&token), None, b""),
            call(&state, "GET", "/api/job", None, None, b""),
            call(&state, "POST", "/api/job", Some(&token), None, b""),
        ] {
            assert!(
                !has_cors_header(&response),
                "unexpected CORS header: {:?}",
                response.headers
            );
        }

        // A browser preflight is just an unsupported method: no OPTIONS handler, no CORS grant.
        let preflight = call(
            &state,
            "OPTIONS",
            "/api/job",
            None,
            Some("application/json"),
            b"",
        );
        assert_eq!(preflight.status, 405);
        assert_eq!(preflight.header("Allow"), Some("GET"));
        assert!(!has_cors_header(&preflight));

        let unknown = call(&state, "OPTIONS", "/api/nope", None, None, b"");
        assert_eq!(unknown.status, 404);
        assert!(!has_cors_header(&unknown));

        // LAN filtering still applies before the method check.
        let public = call_from(
            &state,
            "OPTIONS",
            "/api/job",
            None,
            None,
            b"",
            "8.8.8.8".parse().unwrap(),
        );
        assert_eq!(public.status, 403);
        assert!(!has_cors_header(&public));
    }

    #[test]
    fn authentication_is_still_required_without_cors() {
        let (state, token) = prepared_state();

        let missing = call(&state, "GET", "/api/job", None, None, b"");
        assert_eq!(missing.status, 401);
        assert!(!has_cors_header(&missing));

        let accepted = call(&state, "GET", "/api/job", Some(&token), None, b"");
        assert_eq!(accepted.status, 200);
        assert!(!has_cors_header(&accepted));
    }

    #[test]
    fn unknown_routes_and_wrong_methods_are_rejected() {
        let (state, token) = prepared_state();

        let unknown = call(&state, "GET", "/api/nope", Some(&token), None, b"");
        assert_eq!(unknown.status, 404);

        let wrong = call(&state, "POST", "/api/job", Some(&token), None, b"");
        assert_eq!(wrong.status, 405);
        assert_eq!(wrong.header("Allow"), Some("GET"));

        let wrong = call(&state, "GET", "/api/start", Some(&token), None, b"");
        assert_eq!(wrong.status, 405);
        assert_eq!(wrong.header("Allow"), Some("POST"));

        let wrong = call(&state, "GET", "/api/unlock", Some(&token), None, b"");
        assert_eq!(wrong.status, 405);
        assert_eq!(wrong.header("Allow"), Some("POST"));
    }

    #[test]
    fn bodies_over_the_limit_are_rejected_before_parsing() {
        let (state, token) = prepared_state();
        let body = vec![b' '; MAX_BODY_BYTES + 1];
        let response = call(
            &state,
            "POST",
            "/api/jog",
            Some(&token),
            Some("application/json"),
            &body,
        );
        assert_eq!(response.status, 413);
    }

    #[test]
    fn malformed_and_unknown_jog_fields_are_rejected() {
        let (state, token) = prepared_state();
        for body in [
            br#"{"dx":1,"dy":2,"feed":1000,"extra":true}"#.as_slice(),
            br#"not json"#.as_slice(),
            br#"{"dx":1,"dy":2,"feed":0}"#.as_slice(),
            br#"{"dx":1001,"dy":0,"feed":1000}"#.as_slice(),
        ] {
            let response = call(
                &state,
                "POST",
                "/api/jog",
                Some(&token),
                Some("application/json"),
                body,
            );
            assert_eq!(response.status, 400, "{}", String::from_utf8_lossy(body));
        }
    }

    #[test]
    fn a_valid_jog_reaches_the_machine_and_reports_it_disconnected() {
        let (state, token) = prepared_state();
        let response = call(
            &state,
            "POST",
            "/api/jog",
            Some(&token),
            Some("application/json"),
            br#"{"dx":1,"dy":2,"feed":1000}"#,
        );
        assert_eq!(response.status, 409);
        assert_eq!(json(&response)["error"]["code"], "machine_disconnected");
    }

    #[test]
    fn the_job_manifest_contains_bounds_but_no_gcode_or_token() {
        let (state, token) = prepared_state();
        let response = call(&state, "GET", "/api/job", Some(&token), None, b"");
        assert_eq!(response.status, 200);
        let text = String::from_utf8(response.body.clone()).unwrap();
        assert!(!text.contains("G21"), "{text}");
        assert!(!text.contains(&token), "{text}");
        let value = json(&response);
        assert!(value["job"]["line_count"].as_u64().unwrap() > 0);
        assert!(value["job"]["bounds"]["min"]["x"].is_number());
        assert_eq!(value["job"]["start_from"], "absolute");
        assert_eq!(value["can_start"], false);
        assert_eq!(value["frame_laser_percent"], 1.0);
    }

    #[test]
    fn a_phone_frame_is_laser_off_unless_it_asks_for_the_paired_laser_power() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();

        let normal = call(&state, "POST", "/api/frame", Some(&token), None, b"");
        assert_eq!(normal.status, 200);

        let laser = call(
            &state,
            "POST",
            "/api/frame",
            Some(&token),
            Some("application/json"),
            br#"{"laser":true}"#,
        );
        assert_eq!(laser.status, 200);

        // The phone cannot choose a power: only the boolean field is accepted.
        for body in [
            br#"{"laser":true,"laser_percent":100}"#.as_slice(),
            br#"{"laser_percent":100}"#.as_slice(),
            br#"not json"#.as_slice(),
        ] {
            let response = call(
                &state,
                "POST",
                "/api/frame",
                Some(&token),
                Some("application/json"),
                body,
            );
            assert_eq!(response.status, 400, "{}", String::from_utf8_lossy(body));
        }
    }

    #[test]
    fn a_bad_paired_laser_power_is_refused_and_never_frames() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        state
            .send_session
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .frame_laser_percent = 50.0;

        let response = call(
            &state,
            "POST",
            "/api/frame",
            Some(&token),
            Some("application/json"),
            br#"{"laser":true}"#,
        );

        assert_eq!(response.status, 409);
        assert_eq!(json(&response)["error"]["code"], "not_frameable");
        assert!(json(&response)["error"]["message"]
            .as_str()
            .unwrap()
            .contains("framing laser power"));
    }

    #[test]
    fn clearing_the_prepared_job_keeps_status_and_stop_available() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        state.clear_prepared();

        let job = call(&state, "GET", "/api/job", Some(&token), None, b"");
        assert_eq!(job.status, 409);
        assert_eq!(json(&job)["error"]["code"], "no_prepared_job");

        let start = call(&state, "POST", "/api/start", Some(&token), None, b"");
        assert_eq!(start.status, 409);
        assert_eq!(json(&start)["error"]["code"], "no_prepared_job");

        let status = call(&state, "GET", "/api/status", Some(&token), None, b"");
        assert_eq!(status.status, 200);
        assert_eq!(json(&status)["connected"], true);

        let stop = call(&state, "POST", "/api/stop", Some(&token), None, b"");
        assert_eq!(stop.status, 200);
    }

    #[test]
    fn preparing_again_rotates_the_token_and_invalidates_the_old_one() {
        let (state, old_token) = prepared_state();
        prepare_current_job(&state).unwrap();
        let new_token = state
            .send_session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .token
            .clone();
        assert_ne!(old_token, new_token);

        let old = call(&state, "GET", "/api/job", Some(&old_token), None, b"");
        assert_eq!(old.status, 401);
        let new = call(&state, "GET", "/api/job", Some(&new_token), None, b"");
        assert_eq!(new.status, 200);
    }

    #[test]
    fn a_session_for_an_old_prepared_job_is_rejected() {
        let (state, token) = prepared_state();
        state
            .send_session
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .prepared_id = Uuid::new_v4();

        let response = call(&state, "GET", "/api/job", Some(&token), None, b"");
        assert_eq!(response.status, 401);
    }

    #[test]
    fn status_reports_busy_without_blocking_on_the_controller_lock() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        state.job_running.store(true, Ordering::SeqCst);
        let _held = state.controller.lock().unwrap();

        let started = Instant::now();
        let response = call(&state, "GET", "/api/status", Some(&token), None, b"");
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(response.status, 200);
        let value = json(&response);
        assert_eq!(value["busy"], true);
        assert_eq!(value["job_running"], true);
        assert_eq!(value["connected"], true);
        assert!(value["machine"].is_null());
    }

    #[test]
    fn start_runs_only_the_prepared_job() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();

        let response = call(&state, "POST", "/api/start", Some(&token), None, b"");
        assert_eq!(response.status, 200);
        let deadline = Instant::now() + Duration::from_secs(2);
        while state.job_running.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!state.job_running.load(Ordering::SeqCst));
    }

    #[test]
    fn actions_refuse_to_run_while_a_job_is_running() {
        let (state, token) = prepared_state();
        state.job_running.store(true, Ordering::SeqCst);

        let jog = call(
            &state,
            "POST",
            "/api/jog",
            Some(&token),
            Some("application/json"),
            br#"{"dx":1,"dy":2,"feed":1000}"#,
        );
        assert_eq!(jog.status, 409);
        assert_eq!(json(&jog)["error"]["code"], "busy");

        let frame = call(&state, "POST", "/api/frame", Some(&token), None, b"");
        assert_eq!(frame.status, 409);
        assert_eq!(json(&frame)["error"]["code"], "busy");

        let start = call(&state, "POST", "/api/start", Some(&token), None, b"");
        assert_eq!(start.status, 409);
        assert_eq!(json(&start)["error"]["code"], "busy");

        let unlock = call(&state, "POST", "/api/unlock", Some(&token), None, b"");
        assert_eq!(unlock.status, 409);
        assert_eq!(json(&unlock)["error"]["code"], "busy");
    }

    #[test]
    fn unlock_requires_authentication_and_rejects_a_body() {
        let (state, token) = prepared_state();

        let missing = call(&state, "POST", "/api/unlock", None, None, b"");
        assert_eq!(missing.status, 401);

        let wrong = call(&state, "POST", "/api/unlock", Some("wrong"), None, b"");
        assert_eq!(wrong.status, 401);

        let with_body = call(&state, "POST", "/api/unlock", Some(&token), None, b"{}");
        assert_eq!(with_body.status, 400);
    }

    #[test]
    fn a_valid_unlock_reaches_the_machine_and_keeps_the_prepared_job() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();

        let response = call(&state, "POST", "/api/unlock", Some(&token), None, b"");

        assert_eq!(response.status, 200);
        let value = json(&response);
        assert_eq!(value["ok"], true);
        assert_eq!(value["outcome"], "unlocked");
        assert_eq!(value["machine_state"], "idle");
        assert!(!state.job_running.load(Ordering::SeqCst));
        assert!(state.prepared.lock().unwrap().is_some());
    }

    #[test]
    fn unlock_reports_busy_instead_of_queueing_on_the_controller() {
        let (state, token) = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        let held = state.controller.lock().unwrap();

        let response = call(&state, "POST", "/api/unlock", Some(&token), None, b"");

        assert_eq!(response.status, 409);
        assert_eq!(json(&response)["error"]["code"], "busy");
        drop(held);
    }

    #[test]
    fn unlock_reports_a_disconnected_machine() {
        let (state, token) = prepared_state();

        let response = call(&state, "POST", "/api/unlock", Some(&token), None, b"");

        assert_eq!(response.status, 409);
        assert_eq!(json(&response)["error"]["code"], "machine_disconnected");
    }

    #[test]
    fn unlock_never_claims_success_from_an_alarmed_or_unconfirmed_state() {
        let locked = unlock_response(UnlockReport {
            state: Some(MachineState::Alarm),
        });
        assert_eq!(locked.status, 409);
        assert_eq!(json(&locked)["error"]["code"], "machine_locked");

        let unconfirmed = unlock_response(UnlockReport { state: None });
        assert_eq!(unconfirmed.status, 200);
        let value = json(&unconfirmed);
        assert_eq!(value["outcome"], "sent");
        assert!(value["machine_state"].is_null());
        assert!(value["message"]
            .as_str()
            .unwrap()
            .contains("could not be read"));

        let hold = unlock_response(UnlockReport {
            state: Some(MachineState::Hold),
        });
        assert_eq!(hold.status, 200);
        assert_eq!(json(&hold)["outcome"], "not_ready");
    }

    #[test]
    fn a_poisoned_controller_lock_is_an_internal_error_not_a_success() {
        let (state, token) = prepared_state();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = state.controller.lock().unwrap();
            panic!("poison the controller lock");
        }));
        assert!(poisoned.is_err());

        let response = call(&state, "POST", "/api/unlock", Some(&token), None, b"");

        assert_eq!(response.status, 500);
        assert_eq!(json(&response)["error"]["code"], "internal");
    }

    #[test]
    fn the_phone_remote_is_served_without_authentication_and_with_strict_headers() {
        let (state, token) = prepared_state();
        for (path, content_type, marker) in [
            ("/", "text/html; charset=utf-8", "MakerLaser"),
            ("/index.html", "text/html; charset=utf-8", "remote.js"),
            ("/remote.css", "text/css; charset=utf-8", "button.stop"),
            (
                "/remote.js",
                "text/javascript; charset=utf-8",
                "/api/status",
            ),
        ] {
            let response = call(&state, "GET", path, None, None, b"");
            assert_eq!(response.status, 200, "{path}");
            assert_eq!(
                response.header("Content-Type"),
                Some(content_type),
                "{path}"
            );
            assert_eq!(response.header("Cache-Control"), Some("no-store"), "{path}");
            assert_eq!(
                response.header("X-Content-Type-Options"),
                Some("nosniff"),
                "{path}"
            );
            assert_eq!(
                response.header("Referrer-Policy"),
                Some("no-referrer"),
                "{path}"
            );
            assert_eq!(response.header("X-Frame-Options"), Some("DENY"), "{path}");
            assert_eq!(
                response.header("Cross-Origin-Resource-Policy"),
                Some("same-origin"),
                "{path}"
            );
            let csp = response
                .header("Content-Security-Policy")
                .expect("phone page needs a CSP");
            assert!(csp.contains("default-src 'none'"), "{csp}");
            assert!(csp.contains("script-src 'self'"), "{csp}");
            assert!(csp.contains("style-src 'self'"), "{csp}");
            assert!(csp.contains("connect-src 'self'"), "{csp}");
            assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
            assert!(!has_cors_header(&response), "{path}");
            let body = String::from_utf8(response.body).unwrap();
            assert!(body.contains(marker), "{path}");
            assert!(
                !body.contains(&token),
                "{path} must not contain the access token"
            );
        }
    }

    #[test]
    fn serving_the_phone_page_does_not_authenticate_the_api() {
        let (state, _) = prepared_state();
        assert_eq!(call(&state, "GET", "/", None, None, b"").status, 200);
        let api = call(&state, "GET", "/api/job", None, None, b"");
        assert_eq!(api.status, 401);
        assert!(!has_cors_header(&api));
    }

    #[test]
    fn only_the_fixed_phone_routes_are_public_static_assets() {
        let (state, token) = prepared_state();

        let wrong_method = call(&state, "POST", "/", Some(&token), None, b"");
        assert_eq!(wrong_method.status, 404);
        assert!(wrong_method.header("Content-Security-Policy").is_none());

        let unknown = call(&state, "GET", "/remote.txt", None, None, b"");
        assert_eq!(unknown.status, 404);
        assert!(unknown.header("Content-Security-Policy").is_none());
    }
}
