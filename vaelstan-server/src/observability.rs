//! Opt-in, local-only application log streaming (stage 1).
//!
//! When enabled by the operator (`VAELSTAN_OBS_ENABLED`), the server
//! keeps a bounded in-memory ring of *server-generated structured events*
//! — chat-turn lifecycle outcomes, capture-level changes, and one boot
//! sample-formatting record — and streams them to the page over Server-Sent
//! Events with replay and explicit gap signalling. This module never reads
//! the process log, provider stderr, or framework `tracing` output: the
//! only records that can exist are the ones application code emits through
//! [`ObservabilityState::emit`] / [`ObservabilityState::emit_bypass`], with
//! allowlist-sanitized fields. Prompts, headers, conversation/turn ids, and
//! secrets have no way into a record: messages are static strings chosen by
//! callers here, field keys pass a denylist, and field values are plain-text
//! truncated strings or numbers/bools.
//!
//! Two levels exist and must not be conflated:
//!
//! - The **capture level** (this module) decides which severities the
//!   server records into the ring. It is changed only through the guarded
//!   `POST /api/observability/level` route.
//! - A **viewer filter** is a UI-only display filter; it never affects
//!   what the server captures.
//!
//! Access is fail-closed and local-only. Every route requires the exact
//! loopback `Host`; mutations additionally require the exact loopback
//! `Origin`, and everything except minting requires a valid server-issued
//! session cookie (see the crate README). There is no operator-token
//! configuration to provision or read for this sample. When observability
//! is disabled, every route answers the standardized `503 obs_disabled`
//! error and no state is created.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use laravel::axum::body::{Body, to_bytes};
use laravel::axum::extract::Request as AxumRequest;
use laravel::axum::http::{HeaderMap, Response as HttpResponse};
use laravel::cookie::{Cookie, SameSite};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{IntoResponse, Json, Response, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::api;
use crate::config::TRACE_ID_HEADER;
use crate::handlers::{cookie_value, header_str, json_content_type_ok};
use crate::security;
use crate::state::ServiceState;
use crate::validation::{
    FieldErrors, InvalidRequest, MSG_DUPLICATE_FIELD, MSG_UNKNOWN_FIELD, ObjectFields,
    parse_object, required_string,
};

/// Cookie carrying the server-issued observability session id.
pub const OBS_COOKIE: &str = "vaelstan-obs";
/// Session lifetime for the observability cookie, in seconds.
pub const OBS_SESSION_TTL_SECS: u64 = 3_600;
/// Largest ring retention: events.
pub const RING_MAX_EVENTS: usize = 512;
/// Largest ring retention: serialized bytes across retained records.
pub const RING_MAX_BYTES: usize = 262_144;
/// Largest ring retention: age of the oldest record.
pub const RING_MAX_AGE_SECS: u64 = 900;
/// Maximum concurrent log-stream subscribers (slow viewers are refused,
/// never queued unboundedly).
pub const MAX_SUBSCRIBERS: usize = 4;
/// Broadcast capacity between the ring publisher and live subscribers.
const BROADCAST_CAPACITY: usize = 1_024;
/// Largest accepted body for observability POST routes, in bytes.
const MAX_OBS_BODY_BYTES: usize = 4_096;
/// Maximum ANSI source text sanitized into segments, in bytes.
const MAX_ANSI_SOURCE_BYTES: usize = 4_096;
/// Maximum segments kept per record.
const MAX_SEGMENTS: usize = 32;
/// Maximum stored message length, in characters.
const MAX_MESSAGE_CHARS: usize = 512;
/// Maximum stored string field value length, in characters.
const MAX_FIELD_VALUE_CHARS: usize = 256;

/// The boot sample record's raw text. The truecolor SGR sequence is
/// server-generated static content; the sanitizer below parses it into
/// safe segments before anything is stored or sent.
const DEMO_MESSAGE_RAW: &str =
    "\u{1b}[1;38;2;217;119;6mLog streaming ready\u{1b}[0m sample formatting";

/// Server-side capture severity. A record is captured when its level rank
/// is at most the capture rank (`Off` captures nothing). This is distinct
/// from any client-side viewer filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureLevel {
    /// Capture nothing (control records still bypass, by design).
    Off,
    /// Capture errors only.
    Error,
    /// Capture errors and warnings.
    Warn,
    /// Capture errors, warnings, and informational records.
    Info,
    /// Capture up to debug.
    Debug,
    /// Capture everything this module emits.
    Trace,
}

impl CaptureLevel {
    /// Canonical wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    /// Parses a capture-level name (case-insensitive; `warning` is an
    /// accepted alias for `warn`). Returns `None` for anything else.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Some(Self::Off),
            "error" => Some(Self::Error),
            "warn" | "warning" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            "trace" => Some(Self::Trace),
            _ => None,
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Error => 1,
            Self::Warn => 2,
            Self::Info => 3,
            Self::Debug => 4,
            Self::Trace => 5,
        }
    }

    /// Whether a record at `level` is captured under this level.
    pub fn allows(self, level: LogLevel) -> bool {
        level.rank() <= self.rank()
    }
}

/// Severity of one emitted record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Error severity.
    Error,
    /// Warning severity.
    Warn,
    /// Informational severity.
    Info,
    /// Debug severity.
    Debug,
    /// Trace severity.
    Trace,
}

impl LogLevel {
    /// Canonical wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Error => 1,
            Self::Warn => 2,
            Self::Info => 3,
            Self::Debug => 4,
            Self::Trace => 5,
        }
    }
}

/// One styled text segment of a record message. Segments are rendered by
/// the client as text nodes only (never HTML); `fg` is a `#RRGGBB` color
/// that has passed the server sanitizer (allowlisted SGR only, banned
/// cyan/teal/sky hues replaced with the default foreground).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Segment {
    /// The segment text (terminal controls stripped).
    pub text: String,
    /// Foreground `#RRGGBB`, or `null` for the default foreground.
    pub fg: Option<String>,
    /// Bold SGR was active.
    pub bold: bool,
    /// Dim SGR was active.
    pub dim: bool,
    /// Italic SGR was active.
    pub italic: bool,
}

/// A structured field value on a record. Only these shapes can be stored.
#[derive(Debug, Clone, PartialEq)]
pub enum LogFieldValue {
    /// A string value (control-stripped and truncated before storage).
    Str(String),
    /// An integer value.
    Int(i64),
    /// A boolean value.
    Bool(bool),
}

/// One structured field on a record. Keys pass a denylist (anything
/// containing `secret`/`token`/`password`/`cookie`/`auth`/`prompt`/`text`/
/// `phone`, case-insensitive, plus a safe-key charset) or the field is
/// dropped entirely — never masked, never logged.
#[derive(Debug, Clone, PartialEq)]
pub struct LogField {
    /// Wire key.
    pub key: String,
    /// Sanitized value.
    pub value: LogFieldValue,
}

impl LogField {
    /// A string field.
    pub fn text(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: LogFieldValue::Str(value.into()),
        }
    }

    /// An integer field.
    pub fn int(key: impl Into<String>, value: i64) -> Self {
        Self {
            key: key.into(),
            value: LogFieldValue::Int(value),
        }
    }

    /// A boolean field.
    pub fn boolean(key: impl Into<String>, value: bool) -> Self {
        Self {
            key: key.into(),
            value: LogFieldValue::Bool(value),
        }
    }
}

/// One stored log record. `line` is the plain-text rendering (no ANSI, no
/// controls) used for copy-as-plain-text; `message` is the same text
/// without fields; `segments` carries the safe styling.
#[derive(Debug, Clone, Serialize)]
pub struct LogRecord {
    /// Monotonic per-boot sequence number starting at 1.
    pub seq: u64,
    /// Unix timestamp in milliseconds.
    pub ts_ms: u64,
    /// Severity (`error`/`warn`/`info`/`debug`/`trace`).
    pub level: LogLevel,
    /// Static source target chosen by the emitting code.
    pub target: String,
    /// Plain message text (ANSI parsed out, controls stripped).
    pub message: String,
    /// Sanitized structured fields (sorted by key).
    pub fields: BTreeMap<String, Value>,
    /// Server-generated trace id correlating this record with its request,
    /// or `null` for records with no request (boot/control).
    pub trace_id: Option<String>,
    /// Safe styled segments of the message.
    pub segments: Vec<Segment>,
    /// Plain-text one-line rendering of the whole record.
    pub line: String,
    #[serde(skip)]
    bytes: usize,
}

/// A replay gap: records in `[from, to]` are no longer retained.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GapInfo {
    /// First missing sequence number.
    pub from: u64,
    /// Last missing sequence number.
    pub to: u64,
    /// Why the gap exists (`evicted` or `lagged`).
    pub reason: String,
}

/// Ring retention counters (serialized under `status.ring`).
#[derive(Debug, Clone, Serialize)]
pub struct RingStatus {
    /// Maximum retained events.
    pub capacity: usize,
    /// Current retained serialized bytes.
    pub bytes: usize,
    /// Maximum retained serialized bytes.
    pub max_bytes: usize,
    /// Oldest retained sequence number (0 when empty).
    pub oldest_seq: u64,
    /// Latest assigned sequence number (0 when nothing emitted yet).
    pub latest_seq: u64,
    /// Records evicted from the ring by the retention caps.
    pub dropped: u64,
}

/// Fixed observability limits (serialized under `status.limits`).
#[derive(Debug, Clone, Serialize)]
pub struct ObservabilityLimits {
    /// Ring event cap.
    pub ring_events: usize,
    /// Ring byte cap.
    pub ring_bytes: usize,
    /// Ring age cap, in seconds.
    pub ring_max_age_secs: u64,
    /// Concurrent subscriber cap.
    pub max_subscribers: usize,
}

/// Persisted-metrics availability in the status payload. Counts live in
/// the metrics payload itself (`/api/observability/metrics`); status only
/// reports whether the store is attached, so it stays a cheap sync read.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsStatus {
    /// Whether an opened metrics store is attached to this process.
    pub enabled: bool,
}

/// Status payload for `GET /api/observability/status`.
#[derive(Debug, Clone, Serialize)]
pub struct ObservabilityStatus {
    /// Always `true` here (disabled servers answer `503` instead).
    pub enabled: bool,
    /// Per-boot id; a change means the server restarted.
    pub boot_id: String,
    /// Effective server capture level (not the viewer filter).
    pub capture_level: String,
    /// Ring state.
    pub ring: RingStatus,
    /// Current live subscribers.
    pub subscribers: usize,
    /// Fixed caps.
    pub limits: ObservabilityLimits,
    /// Persisted-metrics availability (see [`MetricsStatus`]).
    pub metrics: MetricsStatus,
}

/// What a stream client is sent on (re)connect: hello state, an optional
/// gap, and the replay records after its `after` sequence.
#[derive(Debug, Clone)]
pub struct StreamSnapshot {
    /// Per-boot id.
    pub boot_id: String,
    /// Effective capture level.
    pub capture_level: String,
    /// Oldest retained sequence (0 when empty).
    pub oldest_seq: u64,
    /// Latest assigned sequence.
    pub latest_seq: u64,
    /// Evicted-record count.
    pub dropped: u64,
    /// Live subscribers.
    pub subscribers: usize,
    /// Gap to signal before replaying, if the client's `after` fell behind.
    pub gap: Option<GapInfo>,
    /// Retained records with `seq > after`, in order.
    pub records: Vec<LogRecord>,
}

struct RingInner {
    records: VecDeque<LogRecord>,
    bytes: usize,
    next_seq: u64,
    dropped: u64,
}

impl RingInner {
    fn prune(&mut self, now_ms: u64) {
        let max_age_ms = RING_MAX_AGE_SECS * 1_000;
        // Age first, anywhere in the ring (timestamps are normally
        // monotonic, but an aged record must never survive the prune).
        let mut index = 0;
        while index < self.records.len() {
            if now_ms.saturating_sub(self.records[index].ts_ms) > max_age_ms {
                let evicted = self.records.remove(index).expect("index in bounds");
                self.bytes = self.bytes.saturating_sub(evicted.bytes);
                self.dropped += 1;
            } else {
                index += 1;
            }
        }
        // Then the count/byte caps from the oldest end.
        while self.records.len() > RING_MAX_EVENTS || self.bytes > RING_MAX_BYTES {
            let Some(evicted) = self.records.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(evicted.bytes);
            self.dropped += 1;
        }
    }

    fn oldest_seq(&self) -> u64 {
        self.records.front().map_or(0, |r| r.seq)
    }

    fn latest_seq(&self) -> u64 {
        self.next_seq.saturating_sub(1)
    }
}

/// Shared observability state: bounded ring, live broadcast, capture
/// level, sessions, and the subscriber gauge. Constructed only when the
/// operator enables observability; when disabled the routes fail closed.
pub struct ObservabilityState {
    boot_id: String,
    capture: Mutex<CaptureLevel>,
    ring: Mutex<RingInner>,
    broadcast: broadcast::Sender<LogRecord>,
    sessions: Mutex<HashMap<String, Instant>>,
    subscribers: Mutex<usize>,
}

/// RAII live-subscriber slot. Dropping it (producer dropped on client
/// disconnect) releases the slot.
pub struct SubscriberGuard {
    state: Arc<ObservabilityState>,
}

impl Drop for SubscriberGuard {
    fn drop(&mut self) {
        let mut count = self.state.subscribers.lock().unwrap();
        *count = count.saturating_sub(1);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Whether `key` may be stored as a field key: safe charset, bounded
/// length, and not on the denylist. Denylist matching is substring-based
/// and case-insensitive; a denied field is dropped, never masked.
fn field_key_allowed(key: &str) -> bool {
    if key.is_empty() || key.len() > 64 {
        return false;
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    let lower = key.to_ascii_lowercase();
    ![
        "secret", "token", "password", "passwd", "cookie", "auth", "prompt", "phone", "api_key",
        "apikey",
    ]
    .iter()
    .any(|denied| lower.contains(denied))
        && lower != "text"
}

/// The hue in degrees (0–360) of a `#RRGGBB` color, or `None` if malformed
/// or achromatic (zero saturation has no hue to ban).
fn hue_degrees(hex: &str) -> Option<f64> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |i: usize| {
        u8::from_str_radix(&digits[i..i + 2], 16)
            .ok()
            .map(f64::from)
    };
    let r = channel(0)? / 255.0;
    let g = channel(2)? / 255.0;
    let b = channel(4)? / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta == 0.0 {
        return None;
    }
    let hue = if max == r {
        (60.0 * ((g - b) / delta) + 360.0) % 360.0
    } else if max == g {
        60.0 * ((b - r) / delta) + 120.0
    } else {
        60.0 * ((r - g) / delta) + 240.0
    };
    Some(hue)
}

/// Whether a `#RRGGBB` truecolor falls in the banned HSL 165–205 band
/// (zero cyan/teal/sky on every surface). Achromatic and malformed values
/// are not banned by hue (malformed values are rejected separately).
pub fn is_banned_hue(hex: &str) -> bool {
    hue_degrees(hex).is_some_and(|hue| (165.0..=205.0).contains(&hue))
}

/// Palette foreground for standard/bright SGR color codes (30–37,
/// 90–97). Cyan codes map to the default foreground (`None`): their hue
/// is in the banned band.
fn palette_fg(code: i64) -> Option<String> {
    let hex = match code {
        30 => "#3a3f4b",
        31 => "#b3261e",
        32 => "#1e7e34",
        33 => "#9a6b00",
        34 => "#2456c8",
        35 => "#a21caf",
        37 => "#e8e8e8",
        90 => "#6b7280",
        91 => "#e5736b",
        92 => "#4cc38a",
        93 => "#e5c07b",
        94 => "#6ea8fe",
        95 => "#d08ae6",
        97 => "#ffffff",
        _ => return None,
    };
    Some(hex.to_owned())
}

fn flush_segment(
    segments: &mut Vec<Segment>,
    buf: &mut String,
    fg: &Option<String>,
    bold: bool,
    dim: bool,
    italic: bool,
) {
    if buf.is_empty() || segments.len() >= MAX_SEGMENTS {
        buf.clear();
        return;
    }
    segments.push(Segment {
        text: std::mem::take(buf),
        fg: fg.clone(),
        bold,
        dim,
        italic,
    });
}

/// Parses SGR styling out of a string into safe segments.
///
/// Allowlist: SGR (`ESC[…m`) parameters `0, 1, 2, 3, 22, 23, 30–37, 39,
/// 90–97` and truecolor foreground `38;2;r;g;b`. Background colors and
/// 256-color forms are consumed but rejected (contrast and palette stay
/// with the themes). Everything else — OSC (including hyperlinks),
/// cursor/erase and other CSI finals, charset escapes — is stripped with
/// its parameters. C0 controls other than `\n`/`\t` are stripped; `\r`
/// is dropped (no overwrite tricks). A truecolor in the banned hue band
/// becomes the default foreground. At most [`MAX_SEGMENTS`] segments are
/// kept from at most [`MAX_ANSI_SOURCE_BYTES`] source bytes.
pub fn sanitize_ansi_segments(input: &str) -> Vec<Segment> {
    // Bound the source first, on a char boundary.
    let bounded: String = input
        .char_indices()
        .take_while(|(byte, _)| *byte < MAX_ANSI_SOURCE_BYTES)
        .map(|(_, ch)| ch)
        .collect();
    let chars: Vec<char> = bounded.chars().collect();

    let mut segments: Vec<Segment> = Vec::new();
    let mut buf = String::new();
    let mut fg: Option<String> = None;
    let (mut bold, mut dim, mut italic) = (false, false, false);

    let mut i = 0;
    while i < chars.len() {
        if segments.len() >= MAX_SEGMENTS {
            break;
        }
        let ch = chars[i];
        if ch == '\u{1b}' {
            if i + 1 >= chars.len() {
                break;
            }
            match chars[i + 1] {
                '[' => {
                    let mut j = i + 2;
                    while j < chars.len() && !('@'..='~').contains(&chars[j]) {
                        j += 1;
                    }
                    if j >= chars.len() {
                        break;
                    }
                    if chars[j] == 'm' {
                        let raw: String = chars[i + 2..j].iter().collect();
                        let params: Vec<i64> = raw
                            .split(';')
                            .map(|piece| {
                                let piece = piece.trim();
                                if piece.is_empty() {
                                    0
                                } else {
                                    piece.parse().unwrap_or(-1)
                                }
                            })
                            .collect();
                        // Style changes split segments; apply onto scratch
                        // state first so one sequence changes one boundary.
                        let (old_fg, old_bold, old_dim, old_italic) =
                            (fg.clone(), bold, dim, italic);
                        let mut k = 0;
                        while k < params.len() {
                            match params[k] {
                                0 => {
                                    fg = None;
                                    bold = false;
                                    dim = false;
                                    italic = false;
                                }
                                1 => bold = true,
                                2 => dim = true,
                                3 => italic = true,
                                22 => {
                                    bold = false;
                                    dim = false;
                                }
                                23 => italic = false,
                                30..=37 | 90..=97 => fg = palette_fg(params[k]),
                                39 => fg = None,
                                38 => {
                                    if k + 4 < params.len()
                                        && params[k + 1] == 2
                                        && (0..=255).contains(&params[k + 2])
                                        && (0..=255).contains(&params[k + 3])
                                        && (0..=255).contains(&params[k + 4])
                                    {
                                        let candidate = format!(
                                            "#{:02x}{:02x}{:02x}",
                                            params[k + 2] as u8,
                                            params[k + 3] as u8,
                                            params[k + 4] as u8
                                        );
                                        fg = if is_banned_hue(&candidate) {
                                            None
                                        } else {
                                            Some(candidate)
                                        };
                                        k += 4;
                                    } else if k + 2 < params.len() && params[k + 1] == 5 {
                                        k += 2; // 256-color: rejected in v1
                                    }
                                }
                                48 => {
                                    if k + 4 < params.len() && params[k + 1] == 2 {
                                        k += 4; // background truecolor: rejected
                                    } else if k + 2 < params.len() && params[k + 1] == 5 {
                                        k += 2; // background 256-color: rejected
                                    }
                                }
                                _ => {}
                            }
                            k += 1;
                        }
                        if fg != old_fg
                            || bold != old_bold
                            || dim != old_dim
                            || italic != old_italic
                        {
                            flush_segment(
                                &mut segments,
                                &mut buf,
                                &old_fg,
                                old_bold,
                                old_dim,
                                old_italic,
                            );
                        }
                    }
                    i = j + 1;
                }
                ']' => {
                    // OSC: consume to BEL or ST (ESC '\').
                    let mut j = i + 2;
                    while j < chars.len() {
                        if chars[j] == '\u{7}' {
                            j += 1;
                            break;
                        }
                        if chars[j] == '\u{1b}' && chars.get(j + 1) == Some(&'\\') {
                            j += 2;
                            break;
                        }
                        j += 1;
                    }
                    i = j;
                }
                other => {
                    // Two-character escapes, plus one extra for charset
                    // intermediates such as ESC ( B.
                    i += 2;
                    if matches!(other, '(' | ')' | '#' | '%') && i < chars.len() {
                        i += 1;
                    }
                }
            }
            continue;
        }
        match ch {
            '\n' | '\t' => buf.push(ch),
            '\r' => {}
            ch if ch.is_control() || ch == '\u{7f}' => {}
            ch => buf.push(ch),
        }
        i += 1;
    }
    flush_segment(&mut segments, &mut buf, &fg, bold, dim, italic);
    segments
}

/// The plain text of a (possibly ANSI-bearing) string: controls and escape
/// sequences stripped, nothing styled. Used for field values and `line`.
pub fn plain_text(input: &str) -> String {
    sanitize_ansi_segments(input)
        .iter()
        .map(|s| s.text.as_str())
        .collect()
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn sanitize_field_value(value: &LogFieldValue) -> Value {
    match value {
        LogFieldValue::Str(text) => {
            Value::String(truncate_chars(&plain_text(text), MAX_FIELD_VALUE_CHARS))
        }
        LogFieldValue::Int(number) => json!(number),
        LogFieldValue::Bool(flag) => json!(flag),
    }
}

fn field_display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

impl ObservabilityState {
    /// Creates state for one boot and emits the boot sample-formatting
    /// record (subject to the initial capture level). Returns `None` only
    /// when the OS random source cannot mint a boot id — callers fail
    /// closed (observability stays disabled) rather than inventing one.
    pub fn new(initial_level: CaptureLevel) -> Option<Arc<Self>> {
        let boot_id = security::random_hex(16)?;
        let (sender, _) = broadcast::channel(BROADCAST_CAPACITY);
        let state = Arc::new(Self {
            boot_id,
            capture: Mutex::new(initial_level),
            ring: Mutex::new(RingInner {
                records: VecDeque::new(),
                bytes: 0,
                next_seq: 1,
                dropped: 0,
            }),
            broadcast: sender,
            sessions: Mutex::new(HashMap::new()),
            subscribers: Mutex::new(0),
        });
        state.emit(
            LogLevel::Info,
            "vaelstan_server::observability",
            DEMO_MESSAGE_RAW,
            &[],
            None,
        );
        Some(state)
    }

    /// The per-boot id (32 lowercase hex). A changed boot id across
    /// reconnects means the server restarted and sequence numbers reset.
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// The effective server capture level.
    pub fn capture_level(&self) -> CaptureLevel {
        *self.capture.lock().unwrap()
    }

    /// Emits one structured record if `level` passes the capture level.
    /// Returns the assigned sequence, or `None` when filtered out.
    /// `message` may carry allowlisted SGR sequences; they are parsed
    /// into safe segments and never stored raw.
    pub fn emit(
        &self,
        level: LogLevel,
        target: &str,
        message: &str,
        fields: &[LogField],
        trace_id: Option<&str>,
    ) -> Option<u64> {
        if !self.capture_level().allows(level) {
            return None;
        }
        Some(self.append(level, target, message, fields, trace_id))
    }

    /// Emits one record bypassing the capture level. Reserved for the
    /// capture-level change record itself, so tightening the level can
    /// never silence the announcement of the change.
    pub fn emit_bypass(
        &self,
        level: LogLevel,
        target: &str,
        message: &str,
        fields: &[LogField],
        trace_id: Option<&str>,
    ) -> u64 {
        self.append(level, target, message, fields, trace_id)
    }

    fn append(
        &self,
        level: LogLevel,
        target: &str,
        message: &str,
        fields: &[LogField],
        trace_id: Option<&str>,
    ) -> u64 {
        self.append_at(level, target, message, fields, trace_id, now_ms())
    }

    fn append_at(
        &self,
        level: LogLevel,
        target: &str,
        message: &str,
        fields: &[LogField],
        trace_id: Option<&str>,
        ts_ms: u64,
    ) -> u64 {
        let segments = sanitize_ansi_segments(message);
        let plain_message = truncate_chars(
            &segments.iter().map(|s| s.text.as_str()).collect::<String>(),
            MAX_MESSAGE_CHARS,
        );
        let mut stored_fields = BTreeMap::new();
        for field in fields {
            if field_key_allowed(&field.key) {
                stored_fields.insert(field.key.clone(), sanitize_field_value(&field.value));
            }
        }
        let target = truncate_chars(&plain_text(target), 128);
        let mut line = format!(
            "{ts_ms} {} {target} {plain_message}",
            level.as_str().to_ascii_uppercase()
        );
        for (key, value) in &stored_fields {
            line.push_str(&format!(" {key}={}", field_display(value)));
        }
        if let Some(trace_id) = trace_id {
            line.push_str(&format!(" trace_id={trace_id}"));
        }
        let mut record = LogRecord {
            seq: 0,
            ts_ms,
            level,
            target,
            message: plain_message,
            fields: stored_fields,
            trace_id: trace_id.map(ToOwned::to_owned),
            segments,
            line,
            bytes: 0,
        };
        record.bytes = serde_json::to_string(&record).map_or(0, |json| json.len() + 1);

        let seq;
        {
            let mut ring = self.ring.lock().unwrap();
            seq = ring.next_seq;
            ring.next_seq += 1;
            record.seq = seq;
            // Recompute with the real seq for an honest byte count.
            record.bytes = serde_json::to_string(&record).map_or(0, |json| json.len() + 1);
            ring.bytes += record.bytes;
            ring.records.push_back(record.clone());
            ring.prune(now_ms());
        }
        // Non-blocking publish: a full/lagging subscriber resyncs from the
        // ring (see the stream handler); the producer never waits here.
        let _ = self.broadcast.send(record);
        seq
    }

    /// Changes the capture level and emits the (bypass) in-band record
    /// announcing the change, so every connected tail sees it.
    pub fn set_capture_level(&self, level: CaptureLevel, trace_id: Option<&str>) -> CaptureLevel {
        *self.capture.lock().unwrap() = level;
        self.emit_bypass(
            LogLevel::Info,
            "vaelstan_server::observability",
            "Log capture level changed",
            &[LogField::text("outcome", "capture_level_changed")],
            trace_id,
        );
        level
    }

    /// Mints a server-side session and returns its id (the cookie value).
    pub fn issue_session(&self) -> Option<String> {
        let token = security::random_hex(32)?;
        let mut sessions = self.sessions.lock().unwrap();
        let now = Instant::now();
        sessions.retain(|_, expiry| *expiry > now);
        sessions.insert(
            token.clone(),
            now + Duration::from_secs(OBS_SESSION_TTL_SECS),
        );
        Some(token)
    }

    /// Whether `token` is a live server-issued session.
    pub fn session_valid(&self, token: &str) -> bool {
        let mut sessions = self.sessions.lock().unwrap();
        let now = Instant::now();
        sessions.retain(|_, expiry| *expiry > now);
        sessions.contains_key(token)
    }

    /// Acquires one live-subscriber slot, or `None` at the cap.
    pub fn try_acquire_subscriber(self: &Arc<Self>) -> Option<SubscriberGuard> {
        let mut count = self.subscribers.lock().unwrap();
        if *count >= MAX_SUBSCRIBERS {
            return None;
        }
        *count += 1;
        Some(SubscriberGuard {
            state: Arc::clone(self),
        })
    }

    /// Number of live stream subscribers.
    pub fn subscriber_count(&self) -> usize {
        *self.subscribers.lock().unwrap()
    }

    /// Subscribes to live records. Callers subscribe *before* snapshotting
    /// the ring so nothing emitted in between is missed; overlap is
    /// deduplicated by sequence on both sides.
    pub fn subscribe(&self) -> broadcast::Receiver<LogRecord> {
        self.broadcast.subscribe()
    }

    fn ring_status_locked(ring: &RingInner) -> RingStatus {
        RingStatus {
            capacity: RING_MAX_EVENTS,
            bytes: ring.bytes,
            max_bytes: RING_MAX_BYTES,
            oldest_seq: ring.oldest_seq(),
            latest_seq: ring.latest_seq(),
            dropped: ring.dropped,
        }
    }

    /// The status payload (enabled servers only). `metrics_enabled` reports
    /// whether a persisted metrics store is attached (see
    /// [`crate::metrics`]); counts come from the metrics route itself.
    pub fn status(&self, metrics_enabled: bool) -> ObservabilityStatus {
        let ring = self.ring.lock().unwrap();
        ObservabilityStatus {
            enabled: true,
            boot_id: self.boot_id.clone(),
            capture_level: self.capture_level().as_str().to_owned(),
            ring: Self::ring_status_locked(&ring),
            subscribers: self.subscriber_count(),
            limits: ObservabilityLimits {
                ring_events: RING_MAX_EVENTS,
                ring_bytes: RING_MAX_BYTES,
                ring_max_age_secs: RING_MAX_AGE_SECS,
                max_subscribers: MAX_SUBSCRIBERS,
            },
            metrics: MetricsStatus {
                enabled: metrics_enabled,
            },
        }
    }

    /// Snapshots replay state for a client that has seen up to `after`
    /// (`0` = fresh client: replay everything retained, never a gap).
    /// A gap is reported when `after` fell behind the retained window.
    pub fn snapshot(&self, after: u64) -> StreamSnapshot {
        let mut ring = self.ring.lock().unwrap();
        ring.prune(now_ms());
        let oldest_seq = ring.oldest_seq();
        let gap = if after > 0 && oldest_seq > 0 && after < oldest_seq.saturating_sub(1) {
            Some(GapInfo {
                from: after + 1,
                to: oldest_seq - 1,
                reason: "evicted".to_owned(),
            })
        } else {
            None
        };
        let records = ring
            .records
            .iter()
            .filter(|record| record.seq > after)
            .cloned()
            .collect();
        StreamSnapshot {
            boot_id: self.boot_id.clone(),
            capture_level: self.capture_level().as_str().to_owned(),
            oldest_seq,
            latest_seq: ring.latest_seq(),
            dropped: ring.dropped,
            subscribers: self.subscriber_count(),
            gap,
            records,
        }
    }
}

/// The observability session cookie: HttpOnly, SameSite=Strict, scoped to
/// the observability API.
fn obs_cookie(token: String) -> Cookie {
    Cookie::new(OBS_COOKIE, token)
        .path("/api/observability")
        .http_only(true)
        .same_site(SameSite::Strict)
        .max_age(Duration::from_secs(OBS_SESSION_TTL_SECS))
}

fn forbidden_origin(trace: Option<&str>) -> HttpResponse<Body> {
    api::json_error(
        trace,
        StatusCode::FORBIDDEN,
        "forbidden_origin",
        "Request origin is not allowed.",
    )
}

fn forbidden_session(trace: Option<&str>) -> HttpResponse<Body> {
    api::json_error(
        trace,
        StatusCode::FORBIDDEN,
        "observability_forbidden",
        "Request is not allowed.",
    )
}

fn obs_disabled(trace: Option<&str>) -> HttpResponse<Body> {
    api::json_error(
        trace,
        StatusCode::SERVICE_UNAVAILABLE,
        "obs_disabled",
        "Log streaming is not enabled on this server.",
    )
}

/// Resolves the enabled observability state, or the `503 obs_disabled`
/// refusal. Checked after Host (and Origin, for mutations) so disabled
/// servers fail closed without minting anything.
pub(crate) fn require_enabled(
    state: &ServiceState,
    trace: Option<&str>,
) -> Result<Arc<ObservabilityState>, HttpResponse<Body>> {
    match state.observability() {
        Some(obs) => Ok(Arc::clone(obs)),
        None => Err(obs_disabled(trace)),
    }
}

pub(crate) fn check_host(
    state: &ServiceState,
    headers: &HeaderMap,
    trace: Option<&str>,
) -> Result<(), HttpResponse<Body>> {
    if security::host_allowed(header_str(headers, "host").as_deref(), state.config.port) {
        Ok(())
    } else {
        Err(forbidden_origin(trace))
    }
}

/// Mutations must carry the exact loopback Origin.
fn check_origin_required(
    state: &ServiceState,
    headers: &HeaderMap,
    trace: Option<&str>,
) -> Result<(), HttpResponse<Body>> {
    if security::origin_allowed(header_str(headers, "origin").as_deref(), state.config.port) {
        Ok(())
    } else {
        Err(forbidden_origin(trace))
    }
}

/// Reads must carry a valid Origin when they carry one at all.
pub(crate) fn check_origin_if_present(
    state: &ServiceState,
    headers: &HeaderMap,
    trace: Option<&str>,
) -> Result<(), HttpResponse<Body>> {
    match header_str(headers, "origin") {
        Some(origin) if !security::origin_allowed(Some(origin.as_str()), state.config.port) => {
            Err(forbidden_origin(trace))
        }
        _ => Ok(()),
    }
}

/// The server-issued session check every route except minting requires.
pub(crate) fn check_session(
    obs: &ObservabilityState,
    headers: &HeaderMap,
    trace: Option<&str>,
) -> Result<(), HttpResponse<Body>> {
    let valid = cookie_value(headers, OBS_COOKIE).is_some_and(|token| obs.session_valid(&token));
    if valid {
        Ok(())
    } else {
        Err(forbidden_session(trace))
    }
}

/// Reads a bounded JSON request body under the observability cap
/// (declared-length pre-check plus bounded read, like the chat handler).
async fn read_obs_body(
    request: AxumRequest,
    headers: &HeaderMap,
    trace: Option<&str>,
) -> Result<Vec<u8>, HttpResponse<Body>> {
    if let Some(len) =
        header_str(headers, "content-length").and_then(|v| v.trim().parse::<usize>().ok())
        && len > MAX_OBS_BODY_BYTES
    {
        return Err(api::json_error(
            trace,
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Request body is too large.",
        ));
    }
    match to_bytes(request.into_body(), MAX_OBS_BODY_BYTES).await {
        Ok(body) => Ok(body.to_vec()),
        Err(_) => Err(api::json_error(
            trace,
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Request body is too large.",
        )),
    }
}

/// Shared validation entry for observability POST bodies: parses the
/// object, records unknown/duplicate key errors, and hands back the raw
/// pairs plus typed accessor. On malformed JSON the caller answers with
/// the field-less `400` (nothing can be trusted).
struct ParsedBody {
    pairs: Vec<(String, Value)>,
}

impl ParsedBody {
    fn fields(&self) -> ObjectFields<'_> {
        ObjectFields::new(&self.pairs)
    }
}

fn validate_body(body: &[u8], known: &[&str]) -> Result<ParsedBody, InvalidRequest> {
    let pairs = parse_object(body).map_err(|error| match error {
        crate::validation::BodyParseError::MalformedJson => InvalidRequest::MalformedJson,
        crate::validation::BodyParseError::NotAnObject => {
            InvalidRequest::Fields(FieldErrors::object_required())
        }
    })?;
    let mut errors = FieldErrors::new();
    ObjectFields::new(&pairs).validate_keys(known, &mut errors);
    if !errors.is_empty() {
        return Err(InvalidRequest::Fields(errors));
    }
    Ok(ParsedBody { pairs })
}

pub(crate) fn json_success(
    trace_id: &Option<String>,
    value: Value,
    status: StatusCode,
) -> HttpResponse<Body> {
    let mut response = Json(value).with_status(status);
    if let Some(trace_id) = trace_id {
        response = response.with_header(TRACE_ID_HEADER, trace_id.clone());
    }
    response.into_http()
}

/// `POST /api/observability/session` — mints the HttpOnly session cookie.
///
/// Guarded by exact loopback Host + Origin and a strict empty JSON body
/// (`{}`; unknown fields — including any token field — are rejected).
/// There is deliberately no token or password to present: authorization
/// is "same loopback origin, server-issued session", fail-closed when
/// observability is disabled.
pub async fn session_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if let Err(response) = check_host(&state, &headers, trace)
        .and_then(|()| check_origin_required(&state, &headers, trace))
    {
        return response;
    }
    let obs = match require_enabled(&state, trace) {
        Ok(obs) => obs,
        Err(response) => return response,
    };
    if !json_content_type_ok(&headers) {
        return api::json_error(
            trace,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "Expected application/json.",
        );
    }
    let body = match read_obs_body(request, &headers, trace).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    if let Err(error) = validate_body(&body, &[]) {
        return api::invalid_request_response(trace, &error);
    }
    let Some(token) = obs.issue_session() else {
        return api::json_error(
            trace,
            StatusCode::INTERNAL_SERVER_ERROR,
            "observability_unavailable",
            "Log streaming is unavailable.",
        );
    };
    obs.emit(
        LogLevel::Debug,
        "vaelstan_server::observability",
        "Log session issued",
        &[LogField::text("outcome", "session_issued")],
        trace,
    );
    let mut response = Json(json!({"ok": true})).with_status(StatusCode::OK);
    if let Some(trace_id) = &trace_id {
        response = response.with_header(TRACE_ID_HEADER, trace_id.clone());
    }
    response.with_cookie(obs_cookie(token)).into_http()
}

/// Validates a query string against an allowlist, returning the `after`
/// sequence if `allow_after` and one was supplied. Unknown parameters and
/// duplicates are field errors (query strings reject unknown keys at this
/// boundary, like bodies).
fn parse_after_query(query: Option<&str>, allow_after: bool) -> Result<Option<u64>, FieldErrors> {
    let mut errors = FieldErrors::new();
    let mut after: Option<u64> = None;
    let mut seen_after = false;
    let Some(query) = query.filter(|q| !q.is_empty()) else {
        return Ok(None);
    };
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = security::percent_decode(raw_key).unwrap_or_else(|| raw_key.to_owned());
        if !(allow_after && key == "after") {
            errors.add(key, MSG_UNKNOWN_FIELD);
            continue;
        }
        if seen_after {
            errors.add("after", MSG_DUPLICATE_FIELD);
            continue;
        }
        seen_after = true;
        let decoded = security::percent_decode(raw_value).unwrap_or_default();
        match decoded.trim().parse::<u64>() {
            Ok(value) => after = Some(value),
            Err(_) => errors.add("after", "must be a non-negative integer"),
        }
    }
    if errors.is_empty() {
        Ok(after)
    } else {
        Err(errors)
    }
}

fn invalid_query_response(trace: Option<&str>, errors: &FieldErrors) -> HttpResponse<Body> {
    api::invalid_request_response(trace, &InvalidRequest::Fields(errors.clone()))
}

/// `GET /api/observability/status` — boot id, effective capture level,
/// ring state, subscriber count, and fixed limits. Session-guarded; the
/// `capture_level` reported here is the server's, never a viewer filter.
pub async fn status_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if let Err(response) = check_host(&state, &headers, trace)
        .and_then(|()| check_origin_if_present(&state, &headers, trace))
    {
        return response;
    }
    let obs = match require_enabled(&state, trace) {
        Ok(obs) => obs,
        Err(response) => return response,
    };
    if let Err(response) = check_session(&obs, &headers, trace) {
        return response;
    }
    if let Err(errors) = parse_after_query(request.uri().query(), false) {
        return invalid_query_response(trace, &errors);
    }
    let value = serde_json::to_value(obs.status(crate::metrics::metrics_enabled(&state)))
        .unwrap_or(Value::Null);
    json_success(&trace_id, value, StatusCode::OK)
}

/// `POST /api/observability/level` — changes the server capture level.
///
/// Strict body `{"level":"debug"}` (unknown fields rejected). This is a
/// mutation: exact Host + Origin plus a valid session are required. The
/// response names the new capture level; the change is also announced
/// in-band on the log stream. It never affects any viewer's filter.
pub async fn level_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if let Err(response) = check_host(&state, &headers, trace)
        .and_then(|()| check_origin_required(&state, &headers, trace))
    {
        return response;
    }
    let obs = match require_enabled(&state, trace) {
        Ok(obs) => obs,
        Err(response) => return response,
    };
    if !json_content_type_ok(&headers) {
        return api::json_error(
            trace,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "Expected application/json.",
        );
    }
    let body = match read_obs_body(request, &headers, trace).await {
        Ok(body) => body,
        Err(response) => return response,
    };
    let parsed = match validate_body(&body, &["level"]) {
        Ok(parsed) => parsed,
        Err(error) => return api::invalid_request_response(trace, &error),
    };
    let mut errors = FieldErrors::new();
    let level_text = required_string(&parsed.fields(), "level", &mut errors);
    let level = level_text.as_deref().and_then(CaptureLevel::parse);
    if level_text.is_some() && level.is_none() {
        errors.add(
            "level",
            "must be one of off, error, warn, info, debug or trace",
        );
    }
    if !errors.is_empty() {
        return api::invalid_request_response(trace, &InvalidRequest::Fields(errors));
    }
    let Some(level) = level else {
        // Extraction without recording an error cannot yield `None` here;
        // fail closed as a field-less rejection rather than panicking.
        return api::invalid_request_response(trace, &InvalidRequest::MalformedJson);
    };
    if let Err(response) = check_session(&obs, &headers, trace) {
        return response;
    }
    let applied = obs.set_capture_level(level, trace);
    json_success(
        &trace_id,
        json!({"capture_level": applied.as_str(), "level": applied.as_str()}),
        StatusCode::OK,
    )
}

/// `GET /api/observability/logs/stream?after=<seq>` — SSE tail.
///
/// Sends `hello`, then an optional `gap`, then retained records after the
/// requested sequence, then live records. `Last-Event-ID` takes
/// precedence over `?after=` when present. Session-guarded; at most
/// [`MAX_SUBSCRIBERS`] live tails (the next is `429` with `Retry-After`).
pub async fn stream_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if let Err(response) = check_host(&state, &headers, trace)
        .and_then(|()| check_origin_if_present(&state, &headers, trace))
    {
        return response;
    }
    let obs = match require_enabled(&state, trace) {
        Ok(obs) => obs,
        Err(response) => return response,
    };
    if let Err(response) = check_session(&obs, &headers, trace) {
        return response;
    }
    let after = match parse_after_query(request.uri().query(), true) {
        Ok(after) => after,
        Err(errors) => return invalid_query_response(trace, &errors),
    };
    // Last-Event-ID wins over the query form when both are sent.
    let after = match header_str(&headers, "last-event-id") {
        Some(raw) => match raw.trim().parse::<u64>() {
            Ok(value) => Some(value),
            Err(_) => {
                let mut errors = FieldErrors::new();
                errors.add("after", "must be a non-negative integer");
                return invalid_query_response(trace, &errors);
            }
        },
        None => after,
    }
    .unwrap_or(0);

    let Some(guard) = Arc::clone(&obs).try_acquire_subscriber() else {
        return api::json_error_with_retry_after(
            trace,
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_tail_subscribers",
            "Too many log viewers. Try again later.",
            crate::config::RETRY_AFTER_SECS,
        );
    };
    // Subscribe before snapshotting so records emitted in between arrive
    // via the broadcast as well; sequence dedupe keeps exactly-once.
    let mut receiver = obs.subscribe();
    let snapshot = obs.snapshot(after);
    let hello = json!({
        "kind": "hello",
        "boot_id": snapshot.boot_id,
        "oldest_seq": snapshot.oldest_seq,
        "latest_seq": snapshot.latest_seq,
        "capture_level": snapshot.capture_level,
        "dropped": snapshot.dropped,
        "subscribers": snapshot.subscribers,
    });
    let replay = snapshot.records;
    let initial_gap = snapshot.gap;

    let mut stream = EventStream::channel(async move |sse| {
        let send_json = |name: &'static str, value: Value| Event::new(name, Json(value));
        if sse.send(send_json("hello", hello)).await.is_err() {
            return Ok(());
        }
        let mut last_sent = after;
        if let Some(gap) = &initial_gap {
            let value = json!({
                "kind": "gap",
                "from": gap.from,
                "to": gap.to,
                "reason": gap.reason,
            });
            if sse.send(send_json("gap", value)).await.is_err() {
                return Ok(());
            }
        }
        for record in &replay {
            if record.seq <= last_sent {
                continue;
            }
            let value = serde_json::to_value(record).unwrap_or(Value::Null);
            if sse
                .send(Event::new("log", Json(value)).id(record.seq.to_string()))
                .await
                .is_err()
            {
                return Ok(());
            }
            last_sent = record.seq;
        }
        loop {
            match receiver.recv().await {
                Ok(record) => {
                    if record.seq <= last_sent {
                        continue;
                    }
                    let value = serde_json::to_value(&record).unwrap_or(Value::Null);
                    if sse
                        .send(Event::new("log", Json(value)).id(record.seq.to_string()))
                        .await
                        .is_err()
                    {
                        return Ok(());
                    }
                    last_sent = record.seq;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // Resync from the ring: signal the honest gap, then
                    // replay whatever is still retained past `last_sent`.
                    let resync = guard.state.snapshot(last_sent);
                    if let Some(mut gap) = resync.gap {
                        gap.reason = "lagged".to_owned();
                        let value = json!({
                            "kind": "gap",
                            "from": gap.from,
                            "to": gap.to,
                            "reason": gap.reason,
                        });
                        if sse.send(send_json("gap", value)).await.is_err() {
                            return Ok(());
                        }
                    }
                    for record in &resync.records {
                        if record.seq <= last_sent {
                            continue;
                        }
                        let value = serde_json::to_value(record).unwrap_or(Value::Null);
                        if sse
                            .send(Event::new("log", Json(value)).id(record.seq.to_string()))
                            .await
                            .is_err()
                        {
                            return Ok(());
                        }
                        last_sent = record.seq;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            }
        }
    })
    .without_end_event();
    if let Some(trace_id) = &trace_id {
        stream = stream.with_header(TRACE_ID_HEADER, trace_id.clone());
    }
    Response::new(stream).into_http()
}

#[cfg(test)]
mod tests {
    // Unit tests, permitted case (§ Testing: integration first): exact
    // assertions on pure parsers (ANSI sanitizer, level parsing) and on
    // private ring invariants that the public HTTP path can only reach
    // by emitting hundreds of records through real turns. HTTP behaviour
    // is covered end-to-end in `tests/observability_http.rs`.

    use super::*;

    fn texts(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn truecolor_bold_segment_is_kept() {
        let segments = sanitize_ansi_segments("\u{1b}[1;38;2;217;119;6mready\u{1b}[0m plain");
        assert_eq!(texts(&segments), ["ready", " plain"]);
        assert_eq!(segments[0].fg.as_deref(), Some("#d97706"));
        assert!(segments[0].bold);
        assert_eq!(segments[1].fg, None);
        assert!(!segments[1].bold);
    }

    #[test]
    fn osc_hyperlink_and_other_escapes_are_stripped() {
        let segments = sanitize_ansi_segments(
            "a\u{1b}]8;;http://evil.example\u{7}link\u{1b}]8;;\u{7}b\u{1b}[2Kc\u{1b}(Bd",
        );
        assert_eq!(
            plain_text("a\u{1b}]8;;http://evil.example\u{7}link\u{1b}]8;;\u{7}bc\u{1b}(Bd"),
            "alinkbcd"
        );
        assert_eq!(texts(&segments), ["alinkbcd"]);
    }

    #[test]
    fn banned_hue_truecolor_falls_back_bold_survives() {
        // 0;176;204 is a cyan/teal hue (approx 190) inside the banned band.
        let segments = sanitize_ansi_segments("\u{1b}[1;38;2;0;176;204mcyan\u{1b}[0m");
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].fg, None);
        assert!(segments[0].bold);
        assert!(is_banned_hue("#00b0cc"));
        assert!(!is_banned_hue("#d97706"));
        assert!(!is_banned_hue("#808080"), "achromatic has no hue to ban");
    }

    #[test]
    fn background_and_256_color_are_rejected() {
        let segments = sanitize_ansi_segments("\u{1b}[48;2;10;20;30;38;5;196mx\u{1b}[0m");
        assert_eq!(segments.len(), 1);
        assert_eq!(
            segments[0].fg, None,
            "background and 256-color must not set fg"
        );
        assert_eq!(segments[0].text, "x");
    }

    #[test]
    fn palette_cyan_is_default_foreground_other_colors_kept() {
        let segments = sanitize_ansi_segments("\u{1b}[36mcyan\u{1b}[39m\u{1b}[31mred\u{1b}[0m");
        assert_eq!(segments[0].fg, None);
        assert_eq!(segments[1].fg.as_deref(), Some("#b3261e"));
    }

    #[test]
    fn controls_are_stripped_cr_dropped_tab_newline_kept() {
        let segments = sanitize_ansi_segments("a\rb\tc\nd\u{1}e\u{7}f");
        assert_eq!(texts(&segments), ["ab\tc\ndef"]);
    }

    #[test]
    fn segments_and_source_are_capped() {
        let mut raw = String::new();
        for _ in 0..100 {
            raw.push_str("\u{1b}[31ma\u{1b}[32m");
        }
        let segments = sanitize_ansi_segments(&raw);
        assert!(segments.len() <= MAX_SEGMENTS);
        assert_eq!(
            plain_text(&"x".repeat(10_000)).chars().count(),
            MAX_ANSI_SOURCE_BYTES
        );
    }

    #[test]
    fn capture_level_parse_matrix() {
        assert_eq!(CaptureLevel::parse("debug"), Some(CaptureLevel::Debug));
        assert_eq!(CaptureLevel::parse("WARN"), Some(CaptureLevel::Warn));
        assert_eq!(CaptureLevel::parse("warning"), Some(CaptureLevel::Warn));
        assert_eq!(CaptureLevel::parse("off"), Some(CaptureLevel::Off));
        assert_eq!(CaptureLevel::parse("chatty"), None);
        assert_eq!(CaptureLevel::parse(""), None);
        assert_eq!(CaptureLevel::parse("info,app=debug"), None);
    }

    #[test]
    fn capture_level_gates_by_rank() {
        assert!(!CaptureLevel::Off.allows(LogLevel::Error));
        assert!(CaptureLevel::Error.allows(LogLevel::Error));
        assert!(!CaptureLevel::Error.allows(LogLevel::Warn));
        assert!(CaptureLevel::Info.allows(LogLevel::Info));
        assert!(!CaptureLevel::Info.allows(LogLevel::Debug));
        assert!(CaptureLevel::Trace.allows(LogLevel::Trace));
    }

    #[test]
    fn field_denylist_drops_sensitive_keys_and_truncates_values() {
        let state = ObservabilityState::new(CaptureLevel::Trace).unwrap();
        state.emit(
            LogLevel::Info,
            "vaelstan_server::provider",
            "Chat turn finished",
            &[
                LogField::text("outcome", "ok"),
                LogField::text("api_secret", "leak-me-not"),
                LogField::text("auth_header", "Bearer x"),
                LogField::text("prompt", "hello"),
                LogField::text("note", "y".repeat(1_000)),
            ],
            None,
        );
        let snapshot = state.snapshot(0);
        let record = snapshot.records.last().unwrap();
        assert_eq!(record.fields.get("outcome").unwrap(), "ok");
        assert!(!record.fields.contains_key("api_secret"));
        assert!(!record.fields.contains_key("auth_header"));
        assert!(!record.fields.contains_key("prompt"));
        assert_eq!(
            record.fields["note"].as_str().unwrap().chars().count(),
            MAX_FIELD_VALUE_CHARS
        );
        assert!(!record.line.contains("leak-me-not"));
        assert!(!record.line.contains("hello"));
    }

    #[test]
    fn ring_evicts_by_count_and_reports_gap_window() {
        let state = ObservabilityState::new(CaptureLevel::Trace).unwrap();
        for _ in 0..(RING_MAX_EVENTS + 10) {
            state.emit(LogLevel::Info, "t", "m", &[], None);
        }
        let snapshot = state.snapshot(1);
        assert_eq!(snapshot.records.len(), RING_MAX_EVENTS);
        let gap = snapshot.gap.expect("behind-window resume must gap");
        assert_eq!(gap.from, 2);
        assert_eq!(gap.to, snapshot.oldest_seq - 1);
        assert_eq!(gap.reason, "evicted");
        // A fresh client (after=0) replays without a gap, and a client at
        // the window edge resumes without one too.
        assert!(state.snapshot(0).gap.is_none());
        let edge = snapshot.oldest_seq - 1;
        assert!(state.snapshot(edge).gap.is_none());
        assert!(snapshot.dropped >= 10);
    }

    #[test]
    fn ring_evicts_by_age() {
        let state = ObservabilityState::new(CaptureLevel::Trace).unwrap();
        // Seed one ancient record directly, then a fresh one.
        state.append_at(LogLevel::Info, "t", "old", &[], None, 1_000);
        state.emit(LogLevel::Info, "t", "new", &[], None);
        let snapshot = state.snapshot(0);
        assert!(snapshot.records.iter().all(|r| r.message != "old"));
        assert!(snapshot.records.iter().any(|r| r.message == "new"));
    }

    #[test]
    fn level_change_record_bypasses_the_new_filter() {
        let state = ObservabilityState::new(CaptureLevel::Info).unwrap();
        let before = state.snapshot(0).latest_seq;
        state.set_capture_level(CaptureLevel::Off, None);
        let after = state.snapshot(0);
        assert_eq!(
            after.latest_seq,
            before + 1,
            "control record is always appended"
        );
        let record = after.records.last().unwrap();
        assert_eq!(record.message, "Log capture level changed");
        assert_eq!(record.fields["outcome"], "capture_level_changed");
        // Ordinary info records are now filtered out.
        assert_eq!(state.emit(LogLevel::Info, "t", "quiet", &[], None), None);
    }

    #[test]
    fn boot_demo_record_has_safe_truecolor_and_no_raw_escape() {
        let state = ObservabilityState::new(CaptureLevel::Info).unwrap();
        let snapshot = state.snapshot(0);
        let demo = &snapshot.records[0];
        assert_eq!(demo.message, "Log streaming ready sample formatting");
        assert!(!demo.line.contains('\u{1b}'));
        assert_eq!(demo.segments[0].fg.as_deref(), Some("#d97706"));
        assert!(demo.segments[0].bold);
        assert_eq!(state.boot_id().len(), 32);
    }

    #[test]
    fn sessions_are_issued_and_validated_server_side() {
        let state = ObservabilityState::new(CaptureLevel::Info).unwrap();
        let token = state.issue_session().unwrap();
        assert_eq!(token.len(), 64);
        assert!(state.session_valid(&token));
        assert!(!state.session_valid("nope"));
        let other = state.issue_session().unwrap();
        assert_ne!(token, other);
    }
}
