use std::net::IpAddr;

use makerlaser_machine::{GrblStatus, MachineState};
use serde::{Deserialize, Serialize};

use crate::prepared::PreparedJobManifest;

/// The largest request body accepted by the Send to Laser API.
pub(crate) const MAX_BODY_BYTES: usize = 16 * 1024;

/// A strict policy for the fully local phone page: no remote scripts, styles, frames or hosts.
pub(crate) const STATIC_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
img-src 'self' data:; connect-src 'self'; font-src 'self'; frame-ancestors 'none'; \
base-uri 'none'; form-action 'none'; object-src 'none'";

pub(crate) struct ApiRequest<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
    pub peer: IpAddr,
}

pub(crate) struct ApiResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

#[derive(Serialize)]
struct OkBody {
    ok: bool,
}

#[derive(Serialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize)]
struct ErrorDetail {
    code: &'static str,
    message: String,
}

#[derive(Serialize)]
pub(crate) struct JobResponse {
    pub job: PreparedJobManifest,
    pub connected: bool,
    pub busy: bool,
    pub job_running: bool,
    pub can_frame: bool,
    pub can_jog: bool,
    pub can_start: bool,
    /// The desktop's remembered framing power for this session. The phone shows it but cannot
    /// change it; laser-on framing is requested with a boolean, not with a power value.
    pub frame_laser_percent: f64,
}

/// The optional body of `POST /api/frame`. There is deliberately no power field: the power is
/// the desktop's value held in the Send session.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FrameRequest {
    pub laser: bool,
}

#[derive(Serialize)]
pub(crate) struct StatusResponse {
    pub connected: bool,
    pub busy: bool,
    pub job_running: bool,
    pub machine: Option<GrblStatus>,
}

/// What the machine reported after an accepted unlock. `ok` only means the request reached
/// the controller; `outcome` says whether recovery was actually confirmed.
#[derive(Serialize)]
pub(crate) struct UnlockResponse {
    pub ok: bool,
    pub outcome: UnlockOutcome,
    pub machine_state: Option<MachineState>,
    pub message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UnlockOutcome {
    /// The controller left Alarm and reports Idle.
    Unlocked,
    /// The controller left Alarm but is not Idle (Hold, Door, ...).
    NotReady,
    /// `$X` was accepted, but the state could not be read back.
    Sent,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct JogRequest {
    pub dx: f64,
    pub dy: f64,
    pub feed: f64,
}

impl ApiResponse {
    pub(crate) fn json<T: Serialize>(status: u16, value: &T) -> Self {
        let body = match serde_json::to_vec(value) {
            Ok(body) => body,
            Err(_) => return Self::error(500, "internal", "Could not encode the response."),
        };
        ApiResponse {
            status,
            body,
            headers: standard_headers(),
        }
    }

    pub(crate) fn ok() -> Self {
        Self::json(200, &OkBody { ok: true })
    }

    /// A fixed embedded asset for the phone page. It is not JSON and it carries the strict
    /// headers that keep the page local to this origin.
    pub(crate) fn static_asset(content_type: &str, body: &str) -> Self {
        ApiResponse {
            status: 200,
            body: body.as_bytes().to_vec(),
            headers: vec![
                ("Content-Type".to_string(), content_type.to_string()),
                ("Cache-Control".to_string(), "no-store".to_string()),
                ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
                ("Referrer-Policy".to_string(), "no-referrer".to_string()),
                ("X-Frame-Options".to_string(), "DENY".to_string()),
                (
                    "Cross-Origin-Resource-Policy".to_string(),
                    "same-origin".to_string(),
                ),
                (
                    "Content-Security-Policy".to_string(),
                    STATIC_CSP.to_string(),
                ),
            ],
        }
    }

    pub(crate) fn error(status: u16, code: &'static str, message: impl Into<String>) -> Self {
        Self::json(
            status,
            &ErrorBody {
                error: ErrorDetail {
                    code,
                    message: message.into(),
                },
            },
        )
    }

    pub(crate) fn method_not_allowed(allow: &str) -> Self {
        let mut response = Self::error(
            405,
            "method_not_allowed",
            "This method is not allowed for that route.",
        );
        response
            .headers
            .push(("Allow".to_string(), allow.to_string()));
        response
    }

    #[cfg(test)]
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn json_content_type() -> String {
    "application/json; charset=utf-8".to_string()
}

/// The future phone page is served by MakerLaser on this same origin, so no CORS headers are
/// sent. The token is still the only thing that authorises a request.
fn standard_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".to_string(), json_content_type()),
        ("Cache-Control".to_string(), "no-store".to_string()),
        ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
    ]
}
