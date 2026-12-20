//! Loopback request checks and opaque identifier generation.
//!
//! The server binds `127.0.0.1` only, and additionally requires the `Host`
//! (and, for mutations, `Origin`) to name that same loopback authority. This
//! stops other local processes' browsers and DNS-rebinding style requests
//! from driving the chat endpoint: a page on any other origin cannot form a
//! passing `Host`/`Origin` pair for this port.

use std::fs::File;
use std::io::Read;

/// Hex length of a generated conversation id (16 random bytes).
pub const CONVERSATION_ID_BYTES: usize = 16;
/// Hex length of a browser binding token (32 random bytes).
pub const BINDING_TOKEN_BYTES: usize = 32;

/// Returns a lowercase hex string of `n` bytes from the OS random source,
/// or `None` when `/dev/urandom` cannot be read; callers fail the request
/// (or startup) rather than falling back to a predictable value.
pub fn random_hex(n: usize) -> Option<String> {
    let mut buf = vec![0u8; n];
    File::open("/dev/urandom").ok()?.read_exact(&mut buf).ok()?;
    Some(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Generates an opaque conversation id: `chat_` followed by 32 hex chars.
pub fn new_conversation_id() -> Option<String> {
    Some(format!("chat_{}", random_hex(CONVERSATION_ID_BYTES)?))
}

/// Generates a fresh browser binding token (64 hex chars).
pub fn new_binding_token() -> Option<String> {
    random_hex(BINDING_TOKEN_BYTES)
}

/// Generates one server-side trace id (32 lowercase hex chars) for a single
/// request. Always generated here, per request — an inbound `X-Trace-Id`
/// or `traceparent` header is never honoured or propagated, so the value
/// in the response (and, for a turn, stored in its replayable event
/// payloads) correlates only work this server actually did. Returns
/// `None` when the OS random source cannot be read; callers then omit the
/// trace id rather than inventing a predictable one.
pub fn new_trace_id() -> Option<String> {
    random_hex(16)
}

/// Whether `id` has the exact shape of a conversation id this server issued.
pub fn is_conversation_id(id: &str) -> bool {
    id.strip_prefix("chat_").is_some_and(|rest| {
        rest.len() == CONVERSATION_ID_BYTES * 2
            && rest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

/// Whether `turn_id` is acceptable client-chosen idempotency material:
/// 1..=128 characters from `[A-Za-z0-9._-]`.
pub fn is_valid_turn_id(turn_id: &str) -> bool {
    !turn_id.is_empty()
        && turn_id.chars().count() <= super::config::MAX_TURN_ID_CHARS
        && turn_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Whether an OpenCode session id captured from provider output has the
/// expected shape (`ses_` plus 1..=128 safe characters). Anything else is
/// treated as malformed provider output and never stored or replayed.
pub fn is_valid_session_id(id: &str) -> bool {
    id.strip_prefix("ses_").is_some_and(|rest| {
        !rest.is_empty()
            && rest.len() <= 128
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// Constant-time-ish equality for same-length hex tokens.
pub fn token_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// The loopback authorities this server accepts for a given port, as exact
/// `Host` values (bracketed IPv6 included).
fn allowed_authorities(port: u16) -> [String; 3] {
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ]
}

/// Whether a `Host` header value names this server's loopback authority
/// exactly. Comparison of the host part is case-insensitive; the port must
/// match the bound port exactly.
pub fn host_allowed(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host else { return false };
    let allowed = allowed_authorities(port);
    allowed.iter().any(|a| a.eq_ignore_ascii_case(host.trim()))
}

/// Whether an `Origin` header value is exactly this server's loopback origin
/// over `http`. No trailing slash, userinfo, or extra authority is accepted.
pub fn origin_allowed(origin: Option<&str>, port: u16) -> bool {
    let Some(origin) = origin else { return false };
    allowed_authorities(port)
        .iter()
        .any(|a| origin == format!("http://{a}"))
}

/// Percent-decodes a request path into a UTF-8 string, or returns `None`
/// on a bad escape, an embedded NUL, or non-UTF-8 output.
pub fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            let byte = (hi << 4) | lo;
            if byte == 0 {
                return None;
            }
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    // Unit tests, permitted case (§ Testing: integration first): exact
    // assertions on pure parsers/matrices and the constant-time compare,
    // whose behaviour is only weakly observable through the HTTP surface.

    use super::*;

    #[test]
    fn host_matrix() {
        assert!(host_allowed(Some("127.0.0.1:8000"), 8000));
        assert!(host_allowed(Some("localhost:8000"), 8000));
        assert!(host_allowed(Some("LOCALHOST:8000"), 8000));
        assert!(host_allowed(Some("[::1]:8000"), 8000));
        assert!(!host_allowed(Some("127.0.0.1:9000"), 8000));
        assert!(!host_allowed(Some("127.0.0.1"), 8000));
        assert!(!host_allowed(Some("evil.example:8000"), 8000));
        assert!(!host_allowed(Some("127.0.0.1:8000@evil.example"), 8000));
        assert!(!host_allowed(None, 8000));
    }

    #[test]
    fn origin_matrix() {
        assert!(origin_allowed(Some("http://127.0.0.1:8000"), 8000));
        assert!(origin_allowed(Some("http://localhost:8000"), 8000));
        assert!(origin_allowed(Some("http://[::1]:8000"), 8000));
        assert!(!origin_allowed(Some("http://localhost:8000/"), 8000));
        assert!(!origin_allowed(Some("https://localhost:8000"), 8000));
        assert!(!origin_allowed(Some("http://evil.example:8000"), 8000));
        assert!(!origin_allowed(Some("null"), 8000));
        assert!(!origin_allowed(None, 8000));
    }

    #[test]
    fn ids_and_turn_ids() {
        assert!(is_conversation_id("chat_0123456789abcdef0123456789abcdef"));
        assert!(!is_conversation_id("chat_0123"));
        assert!(!is_conversation_id("chat_0123456789ABCDEF0123456789abcdef"));
        assert!(!is_conversation_id("ses_abc"));
        assert!(is_valid_turn_id("turn-1_ABC.def"));
        assert!(!is_valid_turn_id(""));
        assert!(!is_valid_turn_id("has space"));
        assert!(!is_valid_turn_id("has/slash"));
        assert!(is_valid_session_id("ses_494719016ffe85dkDMj0FPRbHK"));
        assert!(!is_valid_session_id("ses_"));
        assert!(!is_valid_session_id("nope"));
        assert!(!is_valid_session_id("ses_has space"));
    }

    #[test]
    fn token_equality() {
        assert!(token_eq("ab12", "ab12"));
        assert!(!token_eq("ab12", "ab13"));
        assert!(!token_eq("ab12", "ab123"));
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("/a%20b/%2e%2e/x").unwrap(), "/a b/../x");
        assert!(percent_decode("/%zz").is_none());
        assert!(percent_decode("/%00").is_none());
        assert!(percent_decode("/%ff").is_none());
        assert_eq!(percent_decode("/plain").unwrap(), "/plain");
    }
}
