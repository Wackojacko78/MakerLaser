use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Extracts a bearer token from `Authorization` or the explicit MakerLaser header.
pub(crate) fn token_from_headers<'a>(headers: &'a [(String, String)]) -> Option<&'a str> {
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("authorization") {
            let value = value.trim();
            if let Some(token) = value
                .get(..7)
                .filter(|prefix| prefix.eq_ignore_ascii_case("bearer "))
                .and_then(|_| value.get(7..))
            {
                let token = token.trim();
                if !token.is_empty() {
                    return Some(token);
                }
            }
        } else if name.eq_ignore_ascii_case("x-makerlaser-token") {
            let token = value.trim();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    None
}

/// Compares tokens without returning early on the first differing byte.
pub(crate) fn secure_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut different = 0u8;
    for (a, b) in left.iter().zip(right) {
        different |= a ^ b;
    }
    different == 0
}

/// True only for loopback, RFC1918 private addresses and link-local addresses. Binding to
/// `0.0.0.0` makes the socket reachable on every interface, so this check is what keeps the
/// API on the home LAN.
pub(crate) fn is_lan_peer(peer: IpAddr) -> bool {
    match peer {
        IpAddr::V4(address) => is_lan_v4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_lan_v4(mapped);
            }
            is_lan_v6(address)
        }
    }
}

fn is_lan_v4(address: Ipv4Addr) -> bool {
    address.is_loopback() || address.is_private() || address.is_link_local()
}

fn is_lan_v6(address: Ipv6Addr) -> bool {
    if address.is_loopback() {
        return true;
    }
    let first = address.segments()[0];
    // fc00::/7 (unique local) and fe80::/10 (link local).
    (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_and_makerlaser_token_headers_work() {
        let headers = vec![("Authorization".to_string(), "Bearer abc123".to_string())];
        assert_eq!(token_from_headers(&headers), Some("abc123"));

        let headers = vec![("X-MakerLaser-Token".to_string(), "  def456  ".to_string())];
        assert_eq!(token_from_headers(&headers), Some("def456"));

        let headers = vec![("Authorization".to_string(), "Basic abc".to_string())];
        assert_eq!(token_from_headers(&headers), None);
    }

    #[test]
    fn token_comparison_is_length_and_content_sensitive() {
        assert!(secure_eq("abc", "abc"));
        assert!(!secure_eq("abc", "abd"));
        assert!(!secure_eq("abc", "abcd"));
        assert!(!secure_eq("", "a"));
    }

    #[test]
    fn only_loopback_and_lan_addresses_are_allowed() {
        for allowed in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.4.2",
            "172.31.255.254",
            "192.168.1.20",
            "169.254.10.2",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.30",
        ] {
            assert!(
                is_lan_peer(allowed.parse().unwrap()),
                "{allowed} should be allowed"
            );
        }
        for denied in ["8.8.8.8", "172.32.0.1", "203.0.113.5", "2001:db8::1"] {
            assert!(
                !is_lan_peer(denied.parse().unwrap()),
                "{denied} should be denied"
            );
        }
    }
}
