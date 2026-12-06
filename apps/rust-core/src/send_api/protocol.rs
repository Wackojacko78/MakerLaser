use std::net::IpAddr;

use makerlaser_machine::GrblStatus;
use serde::{Deserialize, Serialize};

use crate::prepared::PreparedJobManifest;

/// The largest request body accepted by the Send to Laser API.
pub(crate) const MAX_BODY_BYTES: usize = 16 * 1024;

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
}

#[derive(Serialize)]
pub(crate) struct StatusResponse {
    pub connected: bool,
    pub busy: bool,
    pub job_running: bool,
    pub machine: Option<GrblStatus>,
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

    /// A browser preflight. It carries no body and is deliberately unauthenticated: browsers
    /// never send the real request's `Authorization` header on the preflight itself.
    pub(crate) fn preflight() -> Self {
        let mut response = ApiResponse {
            status: 204,
            body: Vec::new(),
            headers: standard_headers(),
        };
        response.headers.extend([
            (
                "Access-Control-Allow-Methods".to_string(),
                ALLOWED_METHODS.to_string(),
            ),
            (
                "Access-Control-Allow-Headers".to_string(),
                ALLOWED_HEADERS.to_string(),
            ),
            ("Access-Control-Max-Age".to_string(), "600".to_string()),
        ]);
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

const ALLOWED_METHODS: &str = "GET, POST, OPTIONS";
const ALLOWED_HEADERS: &str = "Authorization, Content-Type, X-MakerLaser-Token";

fn json_content_type() -> String {
    "application/json; charset=utf-8".to_string()
}

/// The token is the security boundary, not the origin: any page may make the request, but a
/// page without the paired token only learns that the API is there. `*` keeps the phone page
/// working whether it is served by FluidNC, a file or the desktop.
fn standard_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".to_string(), json_content_type()),
        ("Cache-Control".to_string(), "no-store".to_string()),
        ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
        ("Access-Control-Allow-Origin".to_string(), "*".to_string()),
    ]
}
