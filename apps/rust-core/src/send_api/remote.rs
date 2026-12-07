//! Embedded phone remote assets.
//!
//! The page is compiled into MakerLaser so it keeps working without internet access and there
//! are no runtime files to install. It is served by the same local HTTP server as the API, but
//! it is deliberately kept out of the API router: these are fixed, unauthenticated assets. The
//! token arrives in the URL fragment, which browsers do not send to the server.

use super::protocol::ApiResponse;

pub(crate) const INDEX_HTML: &str = include_str!("remote/index.html");
pub(crate) const REMOTE_CSS: &str = include_str!("remote/remote.css");
pub(crate) const REMOTE_JS: &str = include_str!("remote/remote.js");

/// Returns one of the fixed phone-page assets, or `None` so normal API routing continues.
pub(crate) fn static_response(method: &str, path: &str) -> Option<ApiResponse> {
    if method != "GET" {
        return None;
    }
    let (content_type, body) = match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", INDEX_HTML),
        "/remote.css" => ("text/css; charset=utf-8", REMOTE_CSS),
        "/remote.js" => ("text/javascript; charset=utf-8", REMOTE_JS),
        _ => return None,
    };
    Some(ApiResponse::static_asset(content_type, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_assets_are_completely_local() {
        for asset in [INDEX_HTML, REMOTE_CSS, REMOTE_JS] {
            for external in ["http://", "https://", "//cdn", "@import", "localStorage"] {
                assert!(
                    !asset.contains(external),
                    "phone asset must not depend on {external}"
                );
            }
        }
    }

    #[test]
    fn phone_script_never_logs_and_uses_the_fragment_token() {
        assert!(!REMOTE_JS.contains("console."));
        assert!(REMOTE_JS.contains("location.hash"));
        assert!(REMOTE_JS.contains("Authorization"));
        assert!(REMOTE_JS.contains("Bearer"));
        assert!(REMOTE_JS.contains("sessionStorage"));
    }

    #[test]
    fn phone_page_exposes_a_named_unlock_control() {
        assert!(INDEX_HTML.contains("Machine recovery"));
        assert!(INDEX_HTML.contains("id=\"unlock\""));
        assert!(INDEX_HTML.contains("Unlock machine"));
        assert!(INDEX_HTML.contains("aria-live=\"polite\""));
        assert!(REMOTE_JS.contains("'/api/unlock'"));
        assert!(REMOTE_CSS.contains("button.unlock"));
    }

    #[test]
    fn phone_frame_laser_option_starts_off_and_is_not_persisted() {
        assert!(INDEX_HTML.contains("Frame with laser on"));
        assert!(INDEX_HTML.contains("id=\"frame-laser\""));
        assert!(INDEX_HTML.contains("id=\"frame-backdrop\""));
        assert!(REMOTE_JS.contains("let laserFrame = false;"));
        // Only the Send token is stored: a reload or a new pairing cannot restore laser-on
        // framing from a previous visit.
        assert!(!REMOTE_JS.contains("makerlaser.frame"));
    }

    #[test]
    fn fixed_assets_only_answer_get() {
        assert!(static_response("GET", "/").is_some());
        assert!(static_response("GET", "/index.html").is_some());
        assert!(static_response("GET", "/remote.css").is_some());
        assert!(static_response("GET", "/remote.js").is_some());
        assert!(static_response("POST", "/").is_none());
        assert!(static_response("GET", "/api/job").is_none());
        assert!(static_response("GET", "/not-a-page").is_none());
    }
}
