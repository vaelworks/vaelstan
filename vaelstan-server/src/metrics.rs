//! Opt-in, local, persisted application metrics (SQLite sample).
//!
//! When the operator enables metrics (`VAELSTAN_OBS_METRICS_ENABLED`
//! plus an explicit `VAELSTAN_OBS_METRICS_DB` path, and log streaming —
//! see [`crate::observability`]), real sanitized application events are
//! recorded into a bounded in-memory aggregator and flushed to a file-backed
//! SQLite database through the published foundation crates
//! (`neotales-dbapi` + `neotales-dbapi-sqlite` for the driver/pool and
//! `neotales-migration` + `neotales-migration-sqlite` for the checksummed
//! schema — never SQLx, never an unreleased adapter). The browser reads them
//! back through the session-guarded `GET /api/observability/metrics` route
//! behind the same loopback Host/Origin and server-issued session guards as
//! the log tail.
//!
//! Semantics follow OpenTelemetry instrument shapes, but this is a *local
//! sample store*, not native OTLP: there is no OpenTelemetry SDK, no OTLP
//! exporter or collector endpoint. Since migration v2 the same store also
//! persists one local trace per fresh chat turn (a `chat.turn` root span
//! and its `provider.run` child, with duration, terminal outcome, and the
//! approved baggage member) plus one correlated error row per
//! failed/cancelled turn — still sample data written by explicit
//! instrumentation, never SDK spans. The JSON payloads carry instrument
//! name, kind, temporality, and unit per series (and `persistence:
//! "sqlite_sample"` on every read) so the page never has to guess:
//!
//! - **Counter** (`cumulative` temporality): the running total since the
//!   current `boot_id`. A restart legitimately resets it to zero; points
//!   carry their `boot_id`, and window totals are computed per boot segment
//!   (see [`counter_window_delta`]), never by stitching across a restart.
//! - **Gauge** (no temporality): the last observed value.
//! - **Histogram** (`delta` temporality from this sampler): each flushed
//!   point covers one aggregator window `[start_at_ms, observed_at_ms]`
//!   with explicit millisecond bounds, bucket counts aligned to those
//!   bounds plus an implicit `+Inf` bucket, plus count and sum.
//!
//! Recording is synchronous and infallible from the caller's side: it only
//! updates the aggregator (bounded series/attribute cardinalities; excess
//! or non-allowlisted measurements are dropped and counted, never stored).
//! Persistence happens on a background flush (every
//! [`FLUSH_INTERVAL_SECS`] once a handler has spawned it) and on every
//! metrics read, which first flushes pending measurements and samples the
//! live gauges. A flush whose outcome is unknown (dispatched write/commit
//! without an authoritative result) drops that batch and counts it — it is
//! never blindly retried. Retention is bounded by age
//! ([`METRICS_RETENTION_MS`]) and by stored point count
//! ([`MAX_STORED_POINTS`]), pruned inside the flush transaction.
//!
//! Nothing sensitive can be a measurement: instruments and attribute
//! keys/values come from a fixed allowlist (stable outcome codes only —
//! never prompts, ids, paths, provider output, or headers), and the
//! database path never appears in errors or payloads. Traces follow the
//! same rule: span names/kinds/outcomes are closed sets, baggage is the
//! single typed `ui.area` enum member ([`parse_baggage_header`]), error
//! messages are the generic per-code strings, and the only ids stored are
//! the server-generated trace/span ids minted for the turn itself.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use laravel::axum::body::Body;
use laravel::axum::extract::Request as AxumRequest;
use laravel::axum::http::Response as HttpResponse;
use laravel::http::StatusCode;
use neotales_dbapi::{DbError, Parameter, Pool, QueryOptions, Row, RowLimit};
use neotales_dbapi_sqlite::{SqliteConfig, SqliteDurability, SqlitePoolProvider};
use neotales_migration::{Migration, Migrations};
use neotales_migration_sqlite::SqliteBackend;
use serde::Serialize;
use serde_json::Value as JsonValue;

use crate::api;
use crate::observability;
use crate::security;
use crate::state::ServiceState;
use crate::validation::{FieldErrors, InvalidRequest, MSG_DUPLICATE_FIELD, MSG_UNKNOWN_FIELD};

/// Age bound for stored points, in milliseconds (7 days). Older points are
/// pruned during flush; query ranges never exceed it.
pub const METRICS_RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1_000;
/// Hard cap on stored points; the oldest are pruned past it during flush.
pub const MAX_STORED_POINTS: i64 = 100_000;
/// Hard cap on distinct series (instrument + attribute set) kept in memory.
pub const MAX_SERIES: usize = 512;
/// Hard cap on distinct series per instrument.
pub const MAX_SERIES_PER_INSTRUMENT: usize = 64;
/// Hard cap on points returned by one metrics read (all series combined).
pub const MAX_POINTS_RETURNED: usize = 5_000;
/// Background flush interval, in seconds (metrics reads also flush).
pub const FLUSH_INTERVAL_SECS: u64 = 5;
/// Hard cap on stored trace spans; the oldest are pruned past it during flush.
pub const MAX_STORED_SPANS: i64 = 20_000;
/// Hard cap on stored trace errors; the oldest are pruned past it during flush.
pub const MAX_STORED_ERRORS: i64 = 5_000;
/// Hard cap on completed-but-unflushed traces queued in memory (each queued
/// trace occupies two span rows here plus at most one error row, so the
/// pending set can never grow past this between flushes).
pub const MAX_PENDING_TRACES: usize = 64;
/// Default number of traces returned by one traces-list read.
pub const DEFAULT_TRACES_LIMIT: usize = 50;
/// Hard cap on traces returned by one traces-list read.
pub const MAX_TRACES_LIMIT: usize = 100;
/// Default number of errors returned by one errors read.
pub const DEFAULT_ERRORS_LIMIT: usize = 50;
/// Hard cap on errors returned by one errors read.
pub const MAX_ERRORS_LIMIT: usize = 100;
/// Hard cap on spans returned by one trace-detail read. Real traces in this
/// sample hold two spans; the cap only bounds a corrupt/merged row set.
pub const MAX_SPANS_RETURNED: usize = 100;
/// Route template stamped on every trace span and error row recorded for a
/// chat turn. A template only — never a raw path, query, or header value.
pub const TRACE_ROUTE: &str = "/api/chat/turns";
/// Explicit histogram upper bounds in milliseconds. Bucket counts are
/// aligned to these bounds plus one implicit `+Inf` bucket (last entry);
/// a measurement lands in the first bucket whose bound is `>=` it.
pub const HISTOGRAM_BOUNDS_MS: [f64; 10] = [
    5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0, 2_500.0, 5_000.0,
];
/// Migration module name recorded in the ledger.
pub const METRICS_MODULE: &str = "metrics";
/// Migration binding fingerprint recorded in the ledger.
pub const METRICS_FINGERPRINT: &str = "vaelstan/metrics/v1";
/// Ledger table name (the foundation default, so a future adapter adoption
/// shares the same history table).
pub const LEDGER_TABLE: &str = "neotales_migrations";

const MIGRATION_V1: &str = "\
CREATE TABLE metric_series (\
  series_id INTEGER PRIMARY KEY, \
  instrument TEXT NOT NULL, \
  kind TEXT NOT NULL CHECK (kind IN ('counter','gauge','histogram')), \
  temporality TEXT CHECK (temporality IS NULL OR temporality IN ('cumulative','delta')), \
  unit TEXT NOT NULL, \
  attrs_json TEXT NOT NULL, \
  first_at_ms INTEGER NOT NULL, \
  last_at_ms INTEGER NOT NULL, \
  last_value REAL, \
  UNIQUE (instrument, attrs_json)); \
CREATE TABLE metric_points (\
  id INTEGER PRIMARY KEY AUTOINCREMENT, \
  series_id INTEGER NOT NULL REFERENCES metric_series(series_id), \
  boot_id TEXT NOT NULL, \
  start_at_ms INTEGER, \
  observed_at_ms INTEGER NOT NULL, \
  value REAL, \
  bucket_bounds_json TEXT, \
  bucket_counts_json TEXT, \
  count INTEGER, \
  sum REAL); \
CREATE INDEX metric_points_series_time ON metric_points(series_id, observed_at_ms DESC);";

const MIGRATION_V1_DOWN: &str = "\
DROP INDEX IF EXISTS metric_points_series_time; \
DROP TABLE IF EXISTS metric_points; \
DROP TABLE IF EXISTS metric_series;";

/// v2 adds the local trace/error tables. The v1 SQL and the module
/// fingerprint above are deliberately untouched: an existing v1 database
/// upgrades in place (the backend plans only the unapplied v2), and the v1
/// checksum still validates against the new definitions list.
const MIGRATION_V2: &str = "\
CREATE TABLE trace_spans (\
  span_id TEXT PRIMARY KEY, \
  trace_id TEXT NOT NULL, \
  parent_span_id TEXT, \
  boot_id TEXT NOT NULL, \
  name TEXT NOT NULL CHECK (name IN ('chat.turn','provider.run')), \
  kind TEXT NOT NULL CHECK (kind IN ('server','client')), \
  start_at_ms INTEGER NOT NULL, \
  end_at_ms INTEGER NOT NULL, \
  duration_ms INTEGER NOT NULL, \
  status_code TEXT NOT NULL CHECK (status_code IN ('ok','error')), \
  status_code_detail TEXT, \
  outcome TEXT NOT NULL CHECK (outcome IN ('ok','provider_error','timeout','malformed_provider_output','output_too_large','provider_unavailable','cancelled')), \
  baggage_json TEXT NOT NULL DEFAULT '{}'); \
CREATE INDEX trace_spans_trace_start ON trace_spans(trace_id, start_at_ms); \
CREATE INDEX trace_spans_parent_start ON trace_spans(parent_span_id, start_at_ms DESC); \
CREATE TABLE trace_errors (\
  id INTEGER PRIMARY KEY AUTOINCREMENT, \
  at_ms INTEGER NOT NULL, \
  boot_id TEXT NOT NULL, \
  code TEXT NOT NULL CHECK (code IN ('provider_error','timeout','malformed_provider_output','output_too_large','provider_unavailable','cancelled')), \
  message TEXT NOT NULL, \
  route TEXT NOT NULL, \
  trace_id TEXT NOT NULL, \
  span_id TEXT NOT NULL); \
CREATE INDEX trace_errors_at ON trace_errors(at_ms DESC); \
CREATE INDEX trace_errors_trace ON trace_errors(trace_id);";

const MIGRATION_V2_DOWN: &str = "\
DROP INDEX IF EXISTS trace_errors_trace; \
DROP INDEX IF EXISTS trace_errors_at; \
DROP TABLE IF EXISTS trace_errors; \
DROP INDEX IF EXISTS trace_spans_parent_start; \
DROP INDEX IF EXISTS trace_spans_trace_start; \
DROP TABLE IF EXISTS trace_spans;";

/// Objects the migrations manage (for the backend's untracked-object
/// check): every table and index v1 and v2 create.
const MANAGED_OBJECTS: [&str; 9] = [
    "metric_series",
    "metric_points",
    "metric_points_series_time",
    "trace_spans",
    "trace_errors",
    "trace_spans_trace_start",
    "trace_spans_parent_start",
    "trace_errors_at",
    "trace_errors_trace",
];

/// Instrument kind, OpenTelemetry-shaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstrumentKind {
    /// Monotonic cumulative/delta counter.
    Counter,
    /// Last-value gauge.
    Gauge,
    /// Explicit-bucket histogram.
    Histogram,
}

impl InstrumentKind {
    /// Canonical wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Counter => "counter",
            Self::Gauge => "gauge",
            Self::Histogram => "histogram",
        }
    }
}

/// One allowed attribute for an instrument: a fixed key with a closed set
/// of allowed values. Anything outside the allowlist is dropped at the
/// recorder, never stored.
struct AttrSpec {
    key: &'static str,
    required: bool,
    values: &'static [&'static str],
}

const TURN_OUTCOMES: [&str; 8] = [
    "admitted",
    "ok",
    "provider_error",
    "timeout",
    "malformed_provider_output",
    "output_too_large",
    "provider_unavailable",
    "cancelled",
];

const TERMINAL_OUTCOMES: [&str; 7] = [
    "ok",
    "provider_error",
    "timeout",
    "malformed_provider_output",
    "output_too_large",
    "provider_unavailable",
    "cancelled",
];

/// One allowlisted instrument definition.
struct InstrumentSpec {
    name: &'static str,
    kind: InstrumentKind,
    temporality: Option<&'static str>,
    unit: &'static str,
    attrs: &'static [AttrSpec],
}

const OUTCOME_ATTR: [AttrSpec; 1] = [AttrSpec {
    key: "outcome",
    required: true,
    values: &TURN_OUTCOMES,
}];
const TERMINAL_OUTCOME_ATTR: [AttrSpec; 1] = [AttrSpec {
    key: "outcome",
    required: true,
    values: &TERMINAL_OUTCOMES,
}];

/// The closed instrument allowlist. A measurement naming anything else is
/// dropped and counted, never stored.
const INSTRUMENTS: [InstrumentSpec; 5] = [
    InstrumentSpec {
        name: "chat.turns",
        kind: InstrumentKind::Counter,
        temporality: Some("cumulative"),
        unit: "1",
        attrs: &OUTCOME_ATTR,
    },
    InstrumentSpec {
        name: "chat.turns.replayed",
        kind: InstrumentKind::Counter,
        temporality: Some("cumulative"),
        unit: "1",
        attrs: &[],
    },
    InstrumentSpec {
        name: "chat.turn.duration",
        kind: InstrumentKind::Histogram,
        temporality: Some("delta"),
        unit: "ms",
        attrs: &TERMINAL_OUTCOME_ATTR,
    },
    InstrumentSpec {
        name: "chat.active_turns",
        kind: InstrumentKind::Gauge,
        temporality: None,
        unit: "1",
        attrs: &[],
    },
    InstrumentSpec {
        name: "observability.log_subscribers",
        kind: InstrumentKind::Gauge,
        temporality: None,
        unit: "1",
        attrs: &[],
    },
];

/// The one baggage member this sample propagates: which part of the sample
/// UI originated the work. The value set is a closed enum — a baggage value
/// outside it is never persisted (see [`parse_baggage_header`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiArea {
    /// The chat pane (the only surface that starts chat turns today).
    Chat,
    /// The workspace/editor surface.
    Workspace,
    /// The diagnostics (metrics/traces/errors) surface.
    Diagnostics,
}

impl UiArea {
    /// Canonical wire value (`ui.area=<value>` in a `baggage` header, and
    /// the stored baggage JSON value).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Workspace => "workspace",
            Self::Diagnostics => "diagnostics",
        }
    }

    /// Parses one wire value. Returns `None` for anything outside the enum.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "chat" => Some(Self::Chat),
            "workspace" => Some(Self::Workspace),
            "diagnostics" => Some(Self::Diagnostics),
            _ => None,
        }
    }
}

/// Parses an inbound W3C-style `baggage` header under this sample's typed
/// allowlist: exactly the `ui.area` member with a [`UiArea`] enum value may
/// survive, and only as the enum — the raw header is never persisted,
/// logged, or returned. The whole header is dropped (returning `None`, and
/// recording no baggage for the turn) when it is over 256 bytes, has more
/// than four members, has a malformed member, names any other key (many
/// baggage keys carry identifiers this sample must never store), repeats
/// `ui.area`, or carries a value outside the enum. A dropped header never
/// fails the turn. An absent header also returns `None` (no baggage).
pub fn parse_baggage_header(value: Option<&str>) -> Option<UiArea> {
    let value = value?.trim();
    if value.is_empty() || value.len() > 256 {
        return None;
    }
    let members: Vec<&str> = value.split(',').collect();
    if members.len() > 4 {
        return None;
    }
    let mut area: Option<UiArea> = None;
    for member in members {
        let member = member.trim();
        let (key, raw_value) = member.split_once('=')?;
        if key.trim() != "ui.area" {
            return None;
        }
        if area.is_some() {
            return None;
        }
        area = Some(UiArea::parse(raw_value.trim())?);
    }
    area
}

/// Canonical baggage JSON for a span row: the allowlisted `ui.area` member
/// only (`{}` when the turn carried no approved baggage).
fn baggage_json(area: Option<UiArea>) -> String {
    match area {
        Some(area) => serde_json::to_string(&BTreeMap::from([("ui.area", area.as_str())]))
            .unwrap_or_else(|_| "{}".to_owned()),
        None => "{}".to_owned(),
    }
}

/// Whether `id` is a server-shaped trace id: 32 lowercase hex characters
/// and not all zeros. Used to validate recorder inputs, query filters, and
/// rows read back — an inbound trace id is never *adopted* (see
/// [`crate::security::new_trace_id`]), only checked for shape when a caller
/// asks about a trace this server recorded.
fn is_trace_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && id.bytes().any(|b| b != b'0')
}

/// Whether `id` is a server-shaped span id: 16 lowercase hex characters and
/// not all zeros.
fn is_span_id(id: &str) -> bool {
    id.len() == 16
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && id.bytes().any(|b| b != b'0')
}

/// A completed trace handed to [`MetricsStore::record_trace`] by the turn
/// producer at its terminal outcome. Everything here is server-generated or
/// allowlisted by construction: the trace id is the request's
/// server-generated id (never an inbound one), the span ids are minted by
/// the producer, `baggage` is the typed [`UiArea`] the boundary parser
/// approved, and `outcome` must be a stable terminal code. No prompt,
/// conversation/turn id, provider session, header, parent span spec, or
/// provider detail has a field to travel in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedTrace {
    /// Server-generated trace id for the request (32 lowercase hex).
    pub trace_id: String,
    /// Server-generated root span id (`chat.turn`).
    pub root_span_id: String,
    /// Server-generated child span id (`provider.run`).
    pub child_span_id: String,
    /// Approved baggage, if the turn carried any.
    pub baggage: Option<UiArea>,
    /// Stable terminal outcome (`ok` or a terminal error code).
    pub outcome: &'static str,
    /// Root span start (turn admission in the producer), unix ms.
    pub root_start_ms: i64,
    /// Child span start (provider spawn attempt), unix ms.
    pub child_start_ms: i64,
    /// Terminal outcome time for both spans, unix ms.
    pub end_at_ms: i64,
}

/// One span row prepared for storage (internal).
#[derive(Debug, Clone)]
struct SpanRow {
    span_id: String,
    parent_span_id: Option<String>,
    boot_id: String,
    name: &'static str,
    kind: &'static str,
    start_at_ms: i64,
    end_at_ms: i64,
    duration_ms: i64,
    status_code: &'static str,
    status_code_detail: Option<&'static str>,
    outcome: &'static str,
    baggage_json: String,
}

/// One error row prepared for storage (internal).
#[derive(Debug, Clone)]
struct ErrorRow {
    at_ms: i64,
    code: &'static str,
    message: &'static str,
    route: &'static str,
    trace_id: String,
    span_id: String,
}

/// One completed trace queued for the next flush: root and child spans
/// plus the linked error row for a failed/cancelled turn.
#[derive(Debug, Clone)]
struct PendingTrace {
    trace_id: String,
    root: SpanRow,
    child: SpanRow,
    error: Option<ErrorRow>,
}

/// Generic stored message for a trace error code. Turn failures reuse the
/// chat API's generic provider messages; a client-cancelled turn says so
/// plainly instead of blaming the provider. Provider detail never appears.
fn trace_error_message(code: &str) -> &'static str {
    match code {
        "cancelled" => "The turn was cancelled.",
        other => crate::provider::error_message(other),
    }
}

fn spec_for(instrument: &str) -> Option<&'static InstrumentSpec> {
    INSTRUMENTS.iter().find(|spec| spec.name == instrument)
}

/// Sanitized metrics-store failure. Messages are generic: no SQL, values,
/// or filesystem paths are ever included.
#[derive(Debug)]
pub enum MetricsError {
    /// The store configuration is invalid (e.g. empty path or boot id).
    Configuration,
    /// A database operation failed.
    Database,
    /// Opening/migrating the database failed.
    Open,
}

impl fmt::Display for MetricsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration => "metrics configuration is invalid",
            Self::Database => "metrics database operation failed",
            Self::Open => "metrics database could not be opened",
        })
    }
}

impl std::error::Error for MetricsError {}

/// Queryable metrics time range. Ranges are bounded to the retention age;
/// the page toolbar offers exactly these four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricsRange {
    /// Last hour.
    Hour,
    /// Last six hours.
    SixHours,
    /// Last day.
    Day,
    /// Last seven days (the retention bound).
    Week,
}

impl MetricsRange {
    /// Canonical wire name (`range=` query value).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "1h",
            Self::SixHours => "6h",
            Self::Day => "24h",
            Self::Week => "7d",
        }
    }

    /// Parses a wire name. Returns `None` for anything else.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "1h" => Some(Self::Hour),
            "6h" => Some(Self::SixHours),
            "24h" => Some(Self::Day),
            "7d" => Some(Self::Week),
            _ => None,
        }
    }

    /// Window length in milliseconds.
    pub fn duration_ms(self) -> i64 {
        match self {
            Self::Hour => 60 * 60 * 1_000,
            Self::SixHours => 6 * 60 * 60 * 1_000,
            Self::Day => 24 * 60 * 60 * 1_000,
            Self::Week => METRICS_RETENTION_MS,
        }
    }
}

/// One series identity: an allowlisted instrument plus its canonical
/// (sorted-key) attribute set. The canonical JSON of the attributes is the
/// stored identity (`UNIQUE (instrument, attrs_json)`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct SeriesKey {
    instrument: String,
    attrs: BTreeMap<String, String>,
}

impl SeriesKey {
    fn attrs_json(&self) -> String {
        serde_json::to_string(&self.attrs).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// Aggregated state for one series since boot.
#[derive(Debug, Clone)]
struct Agg {
    cumulative: f64,
    flushed_cumulative: Option<f64>,
    gauge: Option<f64>,
    flushed_gauge: Option<f64>,
    hist_counts: Vec<u64>,
    hist_count: u64,
    hist_sum: f64,
    hist_window_start_ms: i64,
}

impl Agg {
    fn new(now_ms: i64) -> Self {
        Self {
            cumulative: 0.0,
            flushed_cumulative: None,
            gauge: None,
            flushed_gauge: None,
            hist_counts: vec![0; HISTOGRAM_BOUNDS_MS.len() + 1],
            hist_count: 0,
            hist_sum: 0.0,
            hist_window_start_ms: now_ms,
        }
    }

    fn counter_dirty(&self) -> bool {
        self.flushed_cumulative != Some(self.cumulative)
    }

    fn gauge_dirty(&self) -> bool {
        self.flushed_gauge != self.gauge && self.gauge.is_some()
    }

    fn hist_dirty(&self) -> bool {
        self.hist_count > 0
    }
}

/// Bounded in-memory aggregator. Recording never touches the database.
#[derive(Debug)]
struct Aggregator {
    map: HashMap<SeriesKey, Agg>,
    max_series: usize,
    max_per_instrument: usize,
    dropped_invalid: u64,
    dropped_cardinality: u64,
    dropped_flush_batches: u64,
    flush_errors: u64,
}

impl Default for Aggregator {
    fn default() -> Self {
        Self::with_caps(MAX_SERIES, MAX_SERIES_PER_INSTRUMENT)
    }
}

impl Aggregator {
    fn with_caps(max_series: usize, max_per_instrument: usize) -> Self {
        Self {
            map: HashMap::new(),
            max_series,
            max_per_instrument,
            dropped_invalid: 0,
            dropped_cardinality: 0,
            dropped_flush_batches: 0,
            flush_errors: 0,
        }
    }

    /// Measurements dropped at the recorder this boot (invalid + oversize
    /// cardinality).
    fn dropped_measurements(&self) -> u64 {
        self.dropped_invalid
            .saturating_add(self.dropped_cardinality)
    }

    /// Series with unflushed changes, judged by the series' own kind (the
    /// shared `Agg` fields for other kinds are inert zeros/None).
    fn pending_series(&self) -> usize {
        self.map
            .iter()
            .filter(
                |(key, agg)| match spec_for(&key.instrument).map(|spec| spec.kind) {
                    Some(InstrumentKind::Counter) => agg.counter_dirty(),
                    Some(InstrumentKind::Gauge) => agg.gauge_dirty(),
                    Some(InstrumentKind::Histogram) => agg.hist_dirty(),
                    None => false,
                },
            )
            .count()
    }

    /// Validates an attribute slice against a spec, returning the canonical
    /// sorted set, or `None` when invalid (unknown/duplicate key, unknown
    /// value, missing required key, oversize).
    fn validate_attrs(
        spec: &InstrumentSpec,
        attrs: &[(&str, &str)],
    ) -> Option<BTreeMap<String, String>> {
        if attrs.len() > 6 {
            return None;
        }
        let mut set: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in attrs {
            let allowed = spec.attrs.iter().find(|attr| attr.key == *key)?;
            if !allowed.values.contains(value) || value.len() > 64 {
                return None;
            }
            if set.insert((*key).to_owned(), (*value).to_owned()).is_some() {
                return None; // duplicate key
            }
        }
        for attr in spec.attrs {
            if attr.required && !set.contains_key(attr.key) {
                return None;
            }
        }
        Some(set)
    }

    /// Admits one series key, enforcing the cardinality caps for *new*
    /// series. Returns `false` (and counts the drop) when capped.
    fn admit(&mut self, key: &SeriesKey) -> bool {
        if self.map.contains_key(key) {
            return true;
        }
        let per_instrument = self
            .map
            .keys()
            .filter(|k| k.instrument == key.instrument)
            .count();
        if self.map.len() >= self.max_series || per_instrument >= self.max_per_instrument {
            self.dropped_cardinality += 1;
            return false;
        }
        self.map.insert(key.clone(), Agg::new(now_ms()));
        true
    }

    fn record_counter(&mut self, instrument: &str, attrs: &[(&str, &str)], delta: f64) {
        let Some(spec) = spec_for(instrument).filter(|s| s.kind == InstrumentKind::Counter) else {
            self.dropped_invalid += 1;
            return;
        };
        if !delta.is_finite() || delta <= 0.0 {
            self.dropped_invalid += 1;
            return;
        }
        let Some(set) = Self::validate_attrs(spec, attrs) else {
            self.dropped_invalid += 1;
            return;
        };
        let key = SeriesKey {
            instrument: instrument.to_owned(),
            attrs: set,
        };
        if self.admit(&key)
            && let Some(agg) = self.map.get_mut(&key)
        {
            agg.cumulative += delta;
        }
    }

    fn record_gauge(&mut self, instrument: &str, attrs: &[(&str, &str)], value: f64) {
        let Some(spec) = spec_for(instrument).filter(|s| s.kind == InstrumentKind::Gauge) else {
            self.dropped_invalid += 1;
            return;
        };
        if !value.is_finite() || value < 0.0 {
            self.dropped_invalid += 1;
            return;
        }
        let Some(set) = Self::validate_attrs(spec, attrs) else {
            self.dropped_invalid += 1;
            return;
        };
        let key = SeriesKey {
            instrument: instrument.to_owned(),
            attrs: set,
        };
        if self.admit(&key)
            && let Some(agg) = self.map.get_mut(&key)
        {
            agg.gauge = Some(value);
        }
    }

    fn record_histogram(&mut self, instrument: &str, attrs: &[(&str, &str)], value_ms: f64) {
        let Some(spec) = spec_for(instrument).filter(|s| s.kind == InstrumentKind::Histogram)
        else {
            self.dropped_invalid += 1;
            return;
        };
        if !value_ms.is_finite() || value_ms < 0.0 {
            self.dropped_invalid += 1;
            return;
        }
        let Some(set) = Self::validate_attrs(spec, attrs) else {
            self.dropped_invalid += 1;
            return;
        };
        let key = SeriesKey {
            instrument: instrument.to_owned(),
            attrs: set,
        };
        if self.admit(&key)
            && let Some(agg) = self.map.get_mut(&key)
        {
            let bucket = HISTOGRAM_BOUNDS_MS
                .iter()
                .position(|bound| value_ms <= *bound)
                .unwrap_or(HISTOGRAM_BOUNDS_MS.len());
            agg.hist_counts[bucket] += 1;
            agg.hist_count += 1;
            agg.hist_sum += value_ms;
        }
    }
}

/// `now` as unix milliseconds (0 before the epoch, which cannot occur for
/// a running server clock but keeps the arithmetic total).
pub(crate) fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis()),
    )
    .unwrap_or(i64::MAX)
}

/// One point prepared for flushing.
#[derive(Debug, Clone)]
struct FlushItem {
    key: SeriesKey,
    point: PointData,
}

/// The flushed snapshot of one series, used to reconcile the aggregator
/// after the write (success or outcome-unknown discard).
#[derive(Debug, Clone)]
struct FlushedSnapshot {
    key: SeriesKey,
    cumulative: Option<f64>,
    gauge: Option<f64>,
    hist_counts: Option<Vec<u64>>,
    hist_count: u64,
    hist_sum: f64,
}

/// One datapoint as stored/returned. Counter and gauge points carry
/// `value`; histogram (delta) points carry bounds/counts/count/sum.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PointView {
    /// Window start for delta points; `null` for cumulative/gauge points.
    pub start_at_ms: Option<i64>,
    /// Observation time.
    pub observed_at_ms: i64,
    /// Boot that produced the point (restart identity for cumulative
    /// counters).
    pub boot_id: String,
    /// Counter cumulative total or gauge last value; `null` for histograms.
    pub value: Option<f64>,
    /// Explicit finite bucket bounds (histograms); counts align with these
    /// plus one trailing `+Inf` bucket.
    pub bucket_bounds: Option<Vec<f64>>,
    /// Bucket counts (histograms), aligned with `bucket_bounds` + `+Inf`.
    pub bucket_counts: Option<Vec<i64>>,
    /// Measurement count in the window (histograms).
    pub count: Option<i64>,
    /// Measurement sum in the window (histograms, unit `ms`).
    pub sum: Option<f64>,
}

type PointData = PointView;

/// One series as returned by the metrics read: identity, latest point,
/// window points, and the server-computed window aggregate. A series with
/// no points in the window has `points: []`, `window.point_count: 0`, and
/// null totals — the explicit "no data in this range", never a fake zero.
#[derive(Debug, Clone, Serialize)]
pub struct SeriesView {
    /// Allowlisted instrument name.
    pub instrument: String,
    /// `counter` / `gauge` / `histogram`.
    pub kind: String,
    /// `cumulative` / `delta`, or `null` for gauges.
    pub temporality: Option<String>,
    /// Unit (`1` dimensionless, `ms` for durations).
    pub unit: String,
    /// Canonical attribute set (allowlist values only).
    pub attrs: BTreeMap<String, String>,
    /// First stored point time for this series.
    pub first_at_ms: i64,
    /// Last stored point time for this series.
    pub last_at_ms: i64,
    /// Latest point overall, or `null` when none is retained.
    pub latest: Option<PointView>,
    /// Points inside the requested window, ascending by time.
    pub points: Vec<PointView>,
    /// Server-computed window aggregate.
    pub window: WindowAgg,
}

/// Window aggregate for one series. Totals are `null` (not zero) when the
/// window holds no points, so "no data" stays distinct from a real zero.
#[derive(Debug, Clone, Default, Serialize)]
pub struct WindowAgg {
    /// Points in the window.
    pub point_count: usize,
    /// Counter increase across the window, summed per boot segment (see
    /// [`counter_window_delta`]); `null` for non-counters / empty windows.
    pub delta: Option<f64>,
    /// Histogram measurement count summed over delta points in the window.
    pub count: Option<i64>,
    /// Histogram sum summed over delta points in the window.
    pub sum: Option<f64>,
    /// Histogram mean (`sum / count`) in `ms`; bucket estimates are never
    /// presented as exact percentiles.
    pub average_ms: Option<f64>,
    /// Histogram bucket counts summed over the window (bounds + `+Inf`).
    pub bucket_counts: Option<Vec<i64>>,
    /// Explicit finite bounds the bucket counts align with.
    pub bucket_bounds: Option<Vec<f64>>,
}

/// Fixed metrics limits echoed in every payload.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsLimits {
    /// Retention age bound, in milliseconds.
    pub retention_ms: i64,
    /// Stored point cap.
    pub max_stored_points: i64,
    /// In-memory series cap.
    pub max_series: usize,
    /// Per-instrument series cap.
    pub max_series_per_instrument: usize,
    /// Points returned per read cap.
    pub max_points_returned: usize,
    /// Background flush interval, in seconds.
    pub flush_interval_secs: u64,
    /// Explicit histogram bounds, in milliseconds.
    pub histogram_bounds_ms: Vec<f64>,
}

/// Per-read counters (this boot, in memory).
#[derive(Debug, Clone, Serialize)]
pub struct MetricsMeta {
    /// Series count in the database.
    pub series_count: usize,
    /// Points included in this payload.
    pub points_returned: usize,
    /// Whether the point cap truncated this payload.
    pub truncated: bool,
    /// Measurements dropped at the recorder this boot.
    pub dropped_measurements: u64,
    /// Flush batches dropped after an unknown outcome this boot.
    pub dropped_flush_batches: u64,
    /// Flush attempts that failed before dispatch this boot.
    pub flush_errors: u64,
    /// Series with unflushed changes at read time (after this read's flush).
    pub pending_series: usize,
}

/// The metrics read payload.
#[derive(Debug, Clone, Serialize)]
pub struct MetricsPayload {
    /// Always `true` here (disabled servers answer `503` instead).
    pub enabled: bool,
    /// Truth tier: local sample store, not a native OTLP export.
    pub persistence: &'static str,
    /// Current process boot id (points from earlier boots carry theirs).
    pub boot_id: String,
    /// Server time of this read, unix ms.
    pub generated_at_ms: i64,
    /// Requested range wire name.
    pub range: String,
    /// Window start, unix ms.
    pub range_start_ms: i64,
    /// Window end (read time), unix ms.
    pub range_end_ms: i64,
    /// Per-series views.
    pub series: Vec<SeriesView>,
    /// Read counters.
    pub meta: MetricsMeta,
    /// Fixed caps.
    pub limits: MetricsLimits,
}

/// Outcome of one flush attempt (internal; surfaced only as counters).
#[derive(Debug, Clone, Copy, Default)]
pub struct FlushOutcome {
    /// Points written.
    pub written: usize,
    /// True when the batch was dropped after an unknown outcome.
    pub dropped_batch: bool,
    /// True when the attempt failed before any authoritative result.
    pub failed: bool,
}

/// One trace as listed by the traces read: the root span's identity,
/// outcome, and timing, with span/error counts for the row.
#[derive(Debug, Clone, Serialize)]
pub struct TraceSummaryView {
    /// Server-generated trace id (32 lowercase hex).
    pub trace_id: String,
    /// Boot that recorded the trace (restart identity).
    pub boot_id: String,
    /// Root span start, unix ms.
    pub start_at_ms: i64,
    /// Root span end (terminal outcome time), unix ms.
    pub end_at_ms: i64,
    /// Root span duration (`end - start`), ms.
    pub duration_ms: i64,
    /// Stable terminal outcome code.
    pub outcome: String,
    /// Root span status (`ok` / `error`).
    pub status_code: String,
    /// Stored span rows for this trace.
    pub span_count: i64,
    /// Stored error rows linked to this trace.
    pub error_count: i64,
}

/// One stored span as returned by the trace-detail read. `baggage` carries
/// only the approved `ui.area` member (decoded defensively: anything else
/// in the stored JSON is dropped here, never rendered).
#[derive(Debug, Clone, Serialize)]
pub struct SpanView {
    /// Server-generated span id (16 lowercase hex).
    pub span_id: String,
    /// Parent span id, or `null` for the root span.
    pub parent_span_id: Option<String>,
    /// Span name (`chat.turn` / `provider.run`).
    pub name: String,
    /// Span kind (`server` / `client`).
    pub kind: String,
    /// Span start, unix ms.
    pub start_at_ms: i64,
    /// Span end, unix ms.
    pub end_at_ms: i64,
    /// Span duration (`end - start`), ms.
    pub duration_ms: i64,
    /// `ok` / `error`.
    pub status_code: String,
    /// Stable error code for error spans; `null` for ok spans.
    pub status_code_detail: Option<String>,
    /// Stable terminal outcome code shared by the trace's spans.
    pub outcome: String,
    /// Approved baggage only (at most `ui.area`).
    pub baggage: BTreeMap<String, String>,
}

/// One stored error row as returned by the errors and trace-detail reads.
/// The message is the generic per-code text; the route is a template; no
/// client identifier, prompt, or provider detail is ever present.
#[derive(Debug, Clone, Serialize)]
pub struct StoredErrorView {
    /// Row id (monotonic within the store).
    pub id: i64,
    /// Error time (the turn's terminal outcome), unix ms.
    pub at_ms: i64,
    /// Boot that recorded the error.
    pub boot_id: String,
    /// Stable error code (the terminal outcome).
    pub code: String,
    /// Generic message for the code.
    pub message: String,
    /// Route template (`/api/chat/turns`).
    pub route: String,
    /// Correlating server-generated trace id.
    pub trace_id: String,
    /// Correlating root span id.
    pub span_id: String,
}

/// Fixed trace/error retention and read caps echoed in trace payloads.
#[derive(Debug, Clone, Serialize)]
pub struct TraceLimits {
    /// Retention age bound shared with metrics, in milliseconds.
    pub retention_ms: i64,
    /// Stored span cap.
    pub max_stored_spans: i64,
    /// Stored error cap.
    pub max_stored_errors: i64,
    /// Traces returned per list read cap.
    pub max_traces_returned: usize,
    /// Errors returned per read cap.
    pub max_errors_returned: usize,
    /// Completed traces queued between flushes cap.
    pub max_pending_traces: usize,
}

const TRACE_SPAN_COUNT_SQL: &str = "SELECT COUNT(*) AS n FROM trace_spans WHERE trace_id = ?";
const TRACE_ERROR_COUNT_SQL: &str = "SELECT COUNT(*) AS n FROM trace_errors WHERE trace_id = ?";

fn trace_limits() -> TraceLimits {
    TraceLimits {
        retention_ms: METRICS_RETENTION_MS,
        max_stored_spans: MAX_STORED_SPANS,
        max_stored_errors: MAX_STORED_ERRORS,
        max_traces_returned: MAX_TRACES_LIMIT,
        max_errors_returned: MAX_ERRORS_LIMIT,
        max_pending_traces: MAX_PENDING_TRACES,
    }
}

/// Per-read trace counters (this boot, in memory).
#[derive(Debug, Clone, Serialize)]
pub struct TracesMeta {
    /// Traces (or errors/spans) included in this payload.
    pub returned: usize,
    /// Traces dropped at the recorder or after an unknown outcome this boot.
    pub dropped_traces: u64,
    /// Completed traces queued but not yet flushed (the reads flush first,
    /// so this is normally the count recorded during the read itself).
    pub pending_traces: usize,
}

/// The traces-list payload (`GET /api/observability/traces`).
#[derive(Debug, Clone, Serialize)]
pub struct TracesPayload {
    /// Always `true` here (a disabled store answers `503` instead).
    pub enabled: bool,
    /// Truth tier: local sample store, not a native OTLP export.
    pub persistence: &'static str,
    /// Current process boot id (traces from earlier boots carry theirs).
    pub boot_id: String,
    /// Server time of this read, unix ms.
    pub generated_at_ms: i64,
    /// Trace summaries, newest first.
    pub traces: Vec<TraceSummaryView>,
    /// Read counters.
    pub meta: TracesMeta,
    /// Fixed caps.
    pub limits: TraceLimits,
}

/// One trace in full (`GET /api/observability/traces/<trace_id>`): the
/// approved baggage, spans in start order, and linked errors.
#[derive(Debug, Clone, Serialize)]
pub struct TraceDetailPayload {
    /// Always `true` here (a disabled store answers `503` instead).
    pub enabled: bool,
    /// Truth tier: local sample store, not a native OTLP export.
    pub persistence: &'static str,
    /// Current process boot id.
    pub boot_id: String,
    /// Server time of this read, unix ms.
    pub generated_at_ms: i64,
    /// The requested trace id.
    pub trace_id: String,
    /// Approved baggage from the root span only (at most `ui.area`).
    pub baggage: BTreeMap<String, String>,
    /// Spans in start order (root first).
    pub spans: Vec<SpanView>,
    /// Error rows linked by trace id, oldest first.
    pub errors: Vec<StoredErrorView>,
    /// Read counters.
    pub meta: TracesMeta,
    /// Fixed caps.
    pub limits: TraceLimits,
}

/// The errors-list payload (`GET /api/observability/errors`).
#[derive(Debug, Clone, Serialize)]
pub struct ErrorsPayload {
    /// Always `true` here (a disabled store answers `503` instead).
    pub enabled: bool,
    /// Truth tier: local sample store, not a native OTLP export.
    pub persistence: &'static str,
    /// Current process boot id (errors from earlier boots carry theirs).
    pub boot_id: String,
    /// Server time of this read, unix ms.
    pub generated_at_ms: i64,
    /// Error rows, newest first.
    pub errors: Vec<StoredErrorView>,
    /// Read counters.
    pub meta: TracesMeta,
    /// Fixed caps.
    pub limits: TraceLimits,
}

/// The persisted metrics store: SQLite pool + in-memory aggregator.
///
/// Constructed through [`MetricsStore::open_async`], which connects the
/// pool and applies the v1 migration — so a store that exists is always
/// backed by a migrated database. Recording is synchronous; flushing and
/// querying are async. The store is shared (`Arc`) for the process and
/// never exposes the database path.
pub struct MetricsStore {
    pool: SqlitePoolProvider,
    boot_id: String,
    aggregator: Mutex<Aggregator>,
    pending_traces: Mutex<VecDeque<PendingTrace>>,
    dropped_traces: AtomicU64,
    flush_lock: tokio::sync::Mutex<()>,
}

impl MetricsStore {
    /// Opens (creating when absent) the SQLite database at `db_path`,
    /// applies the metrics migration, and returns the store bound to
    /// `boot_id` (the observability boot id, so log and metric restart
    /// identity agree). `:memory:` is accepted for tests (single
    /// connection, inherited durability); file-backed paths use WAL +
    /// `synchronous=FULL` via the durable policy.
    ///
    /// # Errors
    /// [`MetricsError::Configuration`] for an empty path or a boot id that
    /// is not 1–64 lowercase hex chars; [`MetricsError::Open`] for any
    /// connect/migration failure (sanitized — the path never appears).
    pub async fn open_async(
        db_path: impl Into<PathBuf>,
        boot_id: impl Into<String>,
    ) -> Result<Arc<Self>, MetricsError> {
        let db_path = db_path.into();
        let boot_id = boot_id.into();
        if db_path.as_os_str().is_empty()
            || boot_id.is_empty()
            || boot_id.len() > 64
            || !boot_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(MetricsError::Configuration);
        }
        let is_memory = db_path.as_os_str() == ":memory:";
        let config = if is_memory {
            SqliteConfig::new(&db_path)
                .busy_timeout(Duration::from_secs(5))
                .max_connections(1)
        } else {
            SqliteConfig::new(&db_path)
                .busy_timeout(Duration::from_secs(5))
                .max_connections(2)
                .durability(SqliteDurability::Durable)
        };
        let pool = SqlitePoolProvider::connect(config)
            .await
            .map_err(|_| MetricsError::Open)?;
        let migration = Migration::new(
            1,
            "create_metric_tables",
            MIGRATION_V1,
            Some(MIGRATION_V1_DOWN.to_owned()),
        )
        .map_err(|_| MetricsError::Open)?;
        // v2 must stay after v1 and v1's SQL must never change: existing
        // databases hold v1's checksum under this module's fingerprint.
        let trace_migration = Migration::new(
            2,
            "create_trace_tables",
            MIGRATION_V2,
            Some(MIGRATION_V2_DOWN.to_owned()),
        )
        .map_err(|_| MetricsError::Open)?;
        let migrations =
            Migrations::new(vec![migration, trace_migration]).map_err(|_| MetricsError::Open)?;
        let backend = SqliteBackend::new(LEDGER_TABLE, 5_000).map_err(|_| MetricsError::Open)?;
        backend
            .up_with_pool(
                &pool,
                METRICS_MODULE,
                &migrations,
                METRICS_FINGERPRINT,
                &MANAGED_OBJECTS,
            )
            .await
            .map_err(|_| MetricsError::Open)?;
        Ok(Arc::new(Self {
            pool,
            boot_id,
            aggregator: Mutex::new(Aggregator::default()),
            pending_traces: Mutex::new(VecDeque::new()),
            dropped_traces: AtomicU64::new(0),
            flush_lock: tokio::sync::Mutex::new(()),
        }))
    }

    /// This process's boot id, stamped on every point flushed from now on.
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    /// Records a counter increment. Invalid instruments/attributes/values
    /// are dropped and counted; this never fails and never touches the
    /// database.
    pub fn record_counter(&self, instrument: &str, attrs: &[(&str, &str)], delta: f64) {
        self.aggregator
            .lock()
            .unwrap()
            .record_counter(instrument, attrs, delta);
    }

    /// Records a gauge value (see [`Self::record_counter`] for drops).
    pub fn record_gauge(&self, instrument: &str, attrs: &[(&str, &str)], value: f64) {
        self.aggregator
            .lock()
            .unwrap()
            .record_gauge(instrument, attrs, value);
    }

    /// Records one histogram measurement in milliseconds (see
    /// [`Self::record_counter`] for drops).
    pub fn record_histogram(&self, instrument: &str, attrs: &[(&str, &str)], value_ms: f64) {
        self.aggregator
            .lock()
            .unwrap()
            .record_histogram(instrument, attrs, value_ms);
    }

    /// Queues one completed trace (root `chat.turn` span, child
    /// `provider.run` span, and — for a non-`ok` outcome — one linked error
    /// row) for the next flush. Synchronous and infallible from the
    /// caller's side, like the metric recorders: it validates ids, outcome,
    /// and timestamps against their allowlists/shapes, and anything invalid
    /// (or beyond the pending cap) is dropped and counted in
    /// [`Self::dropped_traces`], never stored. The producer calls this
    /// exactly once per fresh turn at its terminal outcome, so a duplicate
    /// replay records no spans; span inserts are additionally
    /// `INSERT OR IGNORE` by primary key, so even a re-flushed batch can
    /// never duplicate a span row.
    pub fn record_trace(&self, trace: CompletedTrace) {
        let valid = is_trace_id(&trace.trace_id)
            && is_span_id(&trace.root_span_id)
            && is_span_id(&trace.child_span_id)
            && trace.root_span_id != trace.child_span_id
            && TERMINAL_OUTCOMES.contains(&trace.outcome)
            && trace.root_start_ms >= 0
            && trace.child_start_ms >= trace.root_start_ms
            && trace.end_at_ms >= trace.child_start_ms;
        if !valid {
            self.dropped_traces.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let (status_code, status_code_detail) = if trace.outcome == "ok" {
            ("ok", None)
        } else {
            ("error", Some(trace.outcome))
        };
        let baggage = baggage_json(trace.baggage);
        let root = SpanRow {
            span_id: trace.root_span_id.clone(),
            parent_span_id: None,
            boot_id: self.boot_id.clone(),
            name: "chat.turn",
            kind: "server",
            start_at_ms: trace.root_start_ms,
            end_at_ms: trace.end_at_ms,
            duration_ms: trace.end_at_ms - trace.root_start_ms,
            status_code,
            status_code_detail,
            outcome: trace.outcome,
            baggage_json: baggage.clone(),
        };
        let child = SpanRow {
            span_id: trace.child_span_id.clone(),
            parent_span_id: Some(trace.root_span_id.clone()),
            boot_id: self.boot_id.clone(),
            name: "provider.run",
            kind: "client",
            start_at_ms: trace.child_start_ms,
            end_at_ms: trace.end_at_ms,
            duration_ms: trace.end_at_ms - trace.child_start_ms,
            status_code,
            status_code_detail,
            outcome: trace.outcome,
            baggage_json: baggage,
        };
        let error = (trace.outcome != "ok").then(|| ErrorRow {
            at_ms: trace.end_at_ms,
            code: trace.outcome,
            message: trace_error_message(trace.outcome),
            route: TRACE_ROUTE,
            trace_id: trace.trace_id.clone(),
            span_id: trace.root_span_id.clone(),
        });
        let mut queue = self.pending_traces.lock().unwrap();
        if queue.len() >= MAX_PENDING_TRACES {
            self.dropped_traces.fetch_add(1, Ordering::Relaxed);
            return;
        }
        queue.push_back(PendingTrace {
            trace_id: trace.trace_id.clone(),
            root,
            child,
            error,
        });
    }

    /// Completed traces dropped at the recorder or after an unknown flush
    /// outcome this boot.
    pub fn dropped_traces(&self) -> u64 {
        self.dropped_traces.load(Ordering::Relaxed)
    }

    /// Completed traces queued but not yet flushed.
    pub fn pending_trace_count(&self) -> usize {
        self.pending_traces.lock().unwrap().len()
    }

    /// Records the live gauges for `state` (active turns and log
    /// subscribers). Called by flush paths so gauge points always sample
    /// current truth rather than event-time approximations.
    pub fn sample_gauges(&self, state: &ServiceState) {
        let active = state.active_turn_count();
        self.record_gauge("chat.active_turns", &[], active as f64);
        let subscribers = state
            .observability()
            .map_or(0, |obs| obs.subscriber_count());
        self.record_gauge("observability.log_subscribers", &[], subscribers as f64);
    }

    /// Flushes pending measurements to SQLite in one transaction
    /// (including the retention prune). Serialized with other flushes.
    /// An outcome-unknown failure drops the batch (counted); a
    /// pre-dispatch failure keeps the measurements pending for the next
    /// flush. Either way the outcome is reported only to the caller.
    pub async fn flush(&self) -> FlushOutcome {
        let _guard = self.flush_lock.lock().await;
        let observed = now_ms();
        let (items, snapshots) = {
            let agg = self.aggregator.lock().unwrap();
            let mut keys: Vec<SeriesKey> = agg.map.keys().cloned().collect();
            keys.sort();
            let mut items = Vec::new();
            let mut snapshots = Vec::new();
            for key in keys {
                let Some(state) = agg.map.get(&key) else {
                    continue;
                };
                let Some(spec) = spec_for(&key.instrument) else {
                    continue;
                };
                match spec.kind {
                    InstrumentKind::Counter if state.counter_dirty() => {
                        items.push(FlushItem {
                            key: key.clone(),
                            point: PointView {
                                start_at_ms: None,
                                observed_at_ms: observed,
                                boot_id: self.boot_id.clone(),
                                value: Some(state.cumulative),
                                bucket_bounds: None,
                                bucket_counts: None,
                                count: None,
                                sum: None,
                            },
                        });
                        snapshots.push(FlushedSnapshot {
                            key: key.clone(),
                            cumulative: Some(state.cumulative),
                            gauge: None,
                            hist_counts: None,
                            hist_count: 0,
                            hist_sum: 0.0,
                        });
                    }
                    InstrumentKind::Gauge if state.gauge_dirty() => {
                        let value = state.gauge;
                        items.push(FlushItem {
                            key: key.clone(),
                            point: PointView {
                                start_at_ms: None,
                                observed_at_ms: observed,
                                boot_id: self.boot_id.clone(),
                                value,
                                bucket_bounds: None,
                                bucket_counts: None,
                                count: None,
                                sum: None,
                            },
                        });
                        snapshots.push(FlushedSnapshot {
                            key: key.clone(),
                            cumulative: None,
                            gauge: value,
                            hist_counts: None,
                            hist_count: 0,
                            hist_sum: 0.0,
                        });
                    }
                    InstrumentKind::Histogram if state.hist_dirty() => {
                        items.push(FlushItem {
                            key: key.clone(),
                            point: PointView {
                                start_at_ms: Some(state.hist_window_start_ms),
                                observed_at_ms: observed,
                                boot_id: self.boot_id.clone(),
                                value: None,
                                bucket_bounds: Some(HISTOGRAM_BOUNDS_MS.to_vec()),
                                bucket_counts: Some(
                                    state.hist_counts.iter().map(|c| *c as i64).collect(),
                                ),
                                count: Some(state.hist_count as i64),
                                sum: Some(state.hist_sum),
                            },
                        });
                        snapshots.push(FlushedSnapshot {
                            key: key.clone(),
                            cumulative: None,
                            gauge: None,
                            hist_counts: Some(state.hist_counts.clone()),
                            hist_count: state.hist_count,
                            hist_sum: state.hist_sum,
                        });
                    }
                    _ => {}
                }
            }
            (items, snapshots)
        };
        // Completed traces ride the same transaction (and the same
        // outcome-unknown rule): drain the queue under the flush lock so
        // concurrent recorders only ever append to what the next flush
        // will see.
        let traces: Vec<PendingTrace> = {
            let mut queue = self.pending_traces.lock().unwrap();
            queue.drain(..).collect()
        };
        if items.is_empty() && traces.is_empty() {
            return FlushOutcome::default();
        }
        let written = items.len() + traces.len();
        match self.write_batch(&items, &traces, observed).await {
            Ok(()) => {
                self.reconcile(&snapshots, observed);
                FlushOutcome {
                    written,
                    dropped_batch: false,
                    failed: false,
                }
            }
            Err(error) if error.is_outcome_unknown() => {
                // The batch may or may not be stored; replaying it could
                // double-count histogram windows (and duplicate span rows
                // are only PK-guarded, not worth the risk). Drop it,
                // counted — traces leave the queue either way.
                self.reconcile(&snapshots, observed);
                self.dropped_traces
                    .fetch_add(traces.len() as u64, Ordering::Relaxed);
                let mut agg = self.aggregator.lock().unwrap();
                agg.dropped_flush_batches += 1;
                FlushOutcome {
                    written: 0,
                    dropped_batch: true,
                    failed: false,
                }
            }
            Err(_) => {
                // Nothing was authoritatively written: metrics stay pending
                // in the aggregator (no reconcile), and traces go back to
                // the front of the queue for the next attempt.
                let mut queue = self.pending_traces.lock().unwrap();
                for trace in traces.into_iter().rev() {
                    if queue.len() >= MAX_PENDING_TRACES {
                        self.dropped_traces.fetch_add(1, Ordering::Relaxed);
                    } else {
                        queue.push_front(trace);
                    }
                }
                drop(queue);
                let mut agg = self.aggregator.lock().unwrap();
                agg.flush_errors += 1;
                FlushOutcome {
                    written: 0,
                    dropped_batch: false,
                    failed: true,
                }
            }
        }
    }

    /// Applies flushed snapshots to the aggregator: marks counter/gauge
    /// snapshots as flushed and subtracts histogram snapshots from the
    /// live window (measurements recorded during the write stay pending).
    fn reconcile(&self, snapshots: &[FlushedSnapshot], observed: i64) {
        let mut agg = self.aggregator.lock().unwrap();
        for snap in snapshots {
            let Some(state) = agg.map.get_mut(&snap.key) else {
                continue;
            };
            if let Some(value) = snap.cumulative {
                state.flushed_cumulative = Some(value);
            }
            if snap.gauge.is_some() {
                state.flushed_gauge = snap.gauge;
            }
            if let Some(counts) = &snap.hist_counts {
                for (live, flushed) in state.hist_counts.iter_mut().zip(counts.iter()) {
                    *live = live.saturating_sub(*flushed);
                }
                state.hist_count = state.hist_count.saturating_sub(snap.hist_count);
                state.hist_sum = (state.hist_sum - snap.hist_sum).max(0.0);
                if state.hist_count == 0 {
                    state.hist_window_start_ms = observed;
                }
            }
        }
    }

    /// Writes one batch (metric points and completed traces) plus the
    /// retention prunes in a single transaction.
    async fn write_batch(
        &self,
        items: &[FlushItem],
        traces: &[PendingTrace],
        observed: i64,
    ) -> Result<(), DbError> {
        let mut session = self.pool.acquire_sqlite().await?;
        let mut tx = session.begin_immediate_async().await?;
        let result: Result<(), DbError> = async {
            for item in items {
                let spec = spec_for(&item.key.instrument).expect("allowlisted at record time");
                let attrs_json = item.key.attrs_json();
                let row = tx
                    .fetch_one_async(
                        "INSERT INTO metric_series \
                         (instrument, kind, temporality, unit, attrs_json, first_at_ms, last_at_ms, last_value) \
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
                         ON CONFLICT(instrument, attrs_json) DO UPDATE SET \
                           last_at_ms = excluded.last_at_ms, last_value = excluded.last_value \
                         RETURNING series_id",
                        QueryOptions::new()
                            .bind_text(item.key.instrument.clone())
                            .bind_text(spec.kind.as_str())
                            .bind(
                                spec.temporality.map_or_else(
                                    || Parameter::null(neotales_dbapi::DbType::Text),
                                    Parameter::text,
                                ),
                            )
                            .bind_text(spec.unit)
                            .bind_text(attrs_json)
                            .bind_i64(observed)
                            .bind_i64(observed)
                            .bind(item.point.value.map_or_else(
                                || Parameter::null(neotales_dbapi::DbType::F64),
                                |v| Parameter::f64(v).unwrap_or_else(|_| Parameter::null(neotales_dbapi::DbType::F64)),
                            )),
                    )
                    .await?;
                let series_id: i64 = row.read("series_id")?;
                tx.execute_async(
                    "INSERT INTO metric_points \
                     (series_id, boot_id, start_at_ms, observed_at_ms, value, bucket_bounds_json, bucket_counts_json, count, sum) \
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    QueryOptions::new()
                        .bind_i64(series_id)
                        .bind_text(item.point.boot_id.clone())
                        .bind(item.point.start_at_ms.map_or_else(
                            || Parameter::null(neotales_dbapi::DbType::I64),
                            Parameter::i64,
                        ))
                        .bind_i64(item.point.observed_at_ms)
                        .bind(item.point.value.map_or_else(
                            || Parameter::null(neotales_dbapi::DbType::F64),
                            |v| Parameter::f64(v).unwrap_or_else(|_| Parameter::null(neotales_dbapi::DbType::F64)),
                        ))
                        .bind(json_param(item.point.bucket_bounds.as_ref()))
                        .bind(json_param(item.point.bucket_counts.as_ref()))
                        .bind(item.point.count.map_or_else(
                            || Parameter::null(neotales_dbapi::DbType::I64),
                            Parameter::i64,
                        ))
                        .bind(item.point.sum.map_or_else(
                            || Parameter::null(neotales_dbapi::DbType::F64),
                            |v| Parameter::f64(v).unwrap_or_else(|_| Parameter::null(neotales_dbapi::DbType::F64)),
                        )),
                )
                .await?;
            }
            for trace in traces {
                for span in [&trace.root, &trace.child] {
                    // INSERT OR IGNORE on the span primary key: a batch
                    // replayed after a crash between commit and reconcile
                    // can never duplicate a span row.
                    tx.execute_async(
                        "INSERT OR IGNORE INTO trace_spans \
                         (span_id, trace_id, parent_span_id, boot_id, name, kind, \
                          start_at_ms, end_at_ms, duration_ms, status_code, \
                          status_code_detail, outcome, baggage_json) \
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                        QueryOptions::new()
                            .bind_text(span.span_id.clone())
                            .bind_text(trace.trace_id.clone())
                            .bind(span.parent_span_id.clone().map_or_else(
                                || Parameter::null(neotales_dbapi::DbType::Text),
                                Parameter::text,
                            ))
                            .bind_text(span.boot_id.clone())
                            .bind_text(span.name)
                            .bind_text(span.kind)
                            .bind_i64(span.start_at_ms)
                            .bind_i64(span.end_at_ms)
                            .bind_i64(span.duration_ms)
                            .bind_text(span.status_code)
                            .bind(span.status_code_detail.map_or_else(
                                || Parameter::null(neotales_dbapi::DbType::Text),
                                Parameter::text,
                            ))
                            .bind_text(span.outcome)
                            .bind_text(span.baggage_json.clone()),
                    )
                    .await?;
                }
                if let Some(error) = &trace.error {
                    tx.execute_async(
                        "INSERT INTO trace_errors \
                         (at_ms, boot_id, code, message, route, trace_id, span_id) \
                         VALUES (?, ?, ?, ?, ?, ?, ?)",
                        QueryOptions::new()
                            .bind_i64(error.at_ms)
                            .bind_text(self.boot_id.clone())
                            .bind_text(error.code)
                            .bind_text(error.message)
                            .bind_text(error.route)
                            .bind_text(error.trace_id.clone())
                            .bind_text(error.span_id.clone()),
                    )
                    .await?;
                }
            }
            self.prune(&mut *tx, observed).await?;
            self.prune_traces(&mut *tx, observed).await?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => tx.commit_async().await,
            Err(error) => {
                let _ = tx.rollback_async().await;
                Err(error)
            }
        }
    }

    /// Retention prune inside the flush transaction: age first, then the
    /// stored-point cap, each in bounded batches, then orphaned series.
    async fn prune(
        &self,
        tx: &mut (dyn neotales_dbapi::Transaction<'_> + '_),
        observed: i64,
    ) -> Result<(), DbError> {
        let cutoff = observed.saturating_sub(METRICS_RETENTION_MS);
        for _ in 0..10 {
            let affected = tx
                .execute_async(
                    "DELETE FROM metric_points WHERE id IN \
                     (SELECT id FROM metric_points WHERE observed_at_ms < ? ORDER BY observed_at_ms ASC LIMIT 1000)",
                    QueryOptions::new().bind_i64(cutoff),
                )
                .await?;
            if affected < 1_000 {
                break;
            }
        }
        let count_row = tx
            .fetch_one_async(
                "SELECT COUNT(*) AS n FROM metric_points",
                QueryOptions::new().row_limit(RowLimit::new(1, 64)?),
            )
            .await?;
        let count: i64 = count_row.read("n")?;
        let mut excess = count - MAX_STORED_POINTS;
        while excess > 0 {
            let affected = tx
                .execute_async(
                    "DELETE FROM metric_points WHERE id IN \
                     (SELECT id FROM metric_points ORDER BY observed_at_ms ASC, id ASC LIMIT 1000)",
                    QueryOptions::new(),
                )
                .await?;
            if affected == 0 {
                break;
            }
            excess -= affected as i64;
        }
        tx.execute_async(
            "DELETE FROM metric_series WHERE last_at_ms < ? AND NOT EXISTS \
             (SELECT 1 FROM metric_points WHERE metric_points.series_id = metric_series.series_id)",
            QueryOptions::new().bind_i64(cutoff),
        )
        .await?;
        Ok(())
    }

    /// Retention prune for traces/errors inside the flush transaction:
    /// the shared age bound first, then the stored-row caps, each in
    /// bounded batches oldest-first — the same shape as the metrics prune.
    async fn prune_traces(
        &self,
        tx: &mut (dyn neotales_dbapi::Transaction<'_> + '_),
        observed: i64,
    ) -> Result<(), DbError> {
        let cutoff = observed.saturating_sub(METRICS_RETENTION_MS);
        for _ in 0..10 {
            let affected = tx
                .execute_async(
                    "DELETE FROM trace_spans WHERE span_id IN \
                     (SELECT span_id FROM trace_spans WHERE start_at_ms < ? ORDER BY start_at_ms ASC LIMIT 1000)",
                    QueryOptions::new().bind_i64(cutoff),
                )
                .await?;
            if affected < 1_000 {
                break;
            }
        }
        for _ in 0..10 {
            let affected = tx
                .execute_async(
                    "DELETE FROM trace_errors WHERE id IN \
                     (SELECT id FROM trace_errors WHERE at_ms < ? ORDER BY at_ms ASC LIMIT 1000)",
                    QueryOptions::new().bind_i64(cutoff),
                )
                .await?;
            if affected < 1_000 {
                break;
            }
        }
        let span_row = tx
            .fetch_one_async(
                "SELECT COUNT(*) AS n FROM trace_spans",
                QueryOptions::new().row_limit(RowLimit::new(1, 64)?),
            )
            .await?;
        let span_count: i64 = span_row.read("n")?;
        let mut excess = span_count - MAX_STORED_SPANS;
        for _ in 0..1_000 {
            if excess <= 0 {
                break;
            }
            let affected = tx
                .execute_async(
                    "DELETE FROM trace_spans WHERE span_id IN \
                     (SELECT span_id FROM trace_spans ORDER BY start_at_ms ASC, span_id ASC LIMIT 1000)",
                    QueryOptions::new(),
                )
                .await?;
            if affected == 0 {
                break;
            }
            excess -= affected as i64;
        }
        let error_row = tx
            .fetch_one_async(
                "SELECT COUNT(*) AS n FROM trace_errors",
                QueryOptions::new().row_limit(RowLimit::new(1, 64)?),
            )
            .await?;
        let error_count: i64 = error_row.read("n")?;
        let mut excess = error_count - MAX_STORED_ERRORS;
        for _ in 0..1_000 {
            if excess <= 0 {
                break;
            }
            let affected = tx
                .execute_async(
                    "DELETE FROM trace_errors WHERE id IN \
                     (SELECT id FROM trace_errors ORDER BY at_ms ASC, id ASC LIMIT 1000)",
                    QueryOptions::new(),
                )
                .await?;
            if affected == 0 {
                break;
            }
            excess -= affected as i64;
        }
        Ok(())
    }

    /// Reads all series with their window points and aggregates for
    /// `range`. The caller flushes first (the handler does) so the read
    /// includes everything recorded so far.
    pub async fn query(&self, range: MetricsRange) -> Result<MetricsPayload, MetricsError> {
        let end_ms = now_ms();
        let start_ms = end_ms.saturating_sub(range.duration_ms());
        let series_rows = self
            .fetch_all(
                "SELECT series_id, instrument, kind, temporality, unit, attrs_json, first_at_ms, last_at_ms \
                 FROM metric_series ORDER BY instrument ASC, attrs_json ASC LIMIT 512",
                QueryOptions::new().limit(row_limit(MAX_SERIES, 1_048_576)?),
            )
            .await?;
        let latest_rows = self
            .fetch_all(
                "SELECT s.series_id AS series_id, p.boot_id AS boot_id, p.start_at_ms AS start_at_ms, \
                        p.observed_at_ms AS observed_at_ms, p.value AS value, \
                        p.bucket_bounds_json AS bucket_bounds_json, p.bucket_counts_json AS bucket_counts_json, \
                        p.count AS count, p.sum AS sum \
                 FROM metric_series s LEFT JOIN metric_points p \
                   ON p.id = (SELECT MAX(id) FROM metric_points WHERE series_id = s.series_id) \
                 ORDER BY s.series_id ASC LIMIT 512",
                QueryOptions::new().limit(row_limit(MAX_SERIES, 4_194_304)?),
            )
            .await?;
        let point_rows = self
            .fetch_all(
                "SELECT series_id, boot_id, start_at_ms, observed_at_ms, value, \
                        bucket_bounds_json, bucket_counts_json, count, sum \
                 FROM metric_points WHERE observed_at_ms >= ? \
                 ORDER BY series_id ASC, observed_at_ms ASC, id ASC LIMIT 5000",
                QueryOptions::new()
                    .bind_i64(start_ms)
                    .limit(row_limit(MAX_POINTS_RETURNED, 8_388_608)?),
            )
            .await?;
        let baseline_rows = self
            .fetch_all(
                "SELECT s.series_id AS series_id, p.boot_id AS boot_id, p.value AS value \
                 FROM metric_series s JOIN metric_points p \
                   ON p.id = (SELECT MAX(id) FROM metric_points \
                              WHERE series_id = s.series_id AND observed_at_ms < ?) \
                 LIMIT 512",
                QueryOptions::new()
                    .bind_i64(start_ms)
                    .limit(row_limit(MAX_SERIES, 1_048_576)?),
            )
            .await?;

        let truncated = point_rows.len() >= MAX_POINTS_RETURNED;
        let mut latest_by_series: HashMap<i64, PointView> = HashMap::new();
        for row in &latest_rows {
            if let (Ok(series_id), Ok(point)) = (row.read_at::<i64>(0), decode_point(row, 1))
                && (point.observed_at_ms > 0 || !point.boot_id.is_empty())
            {
                latest_by_series.insert(series_id, point);
            }
        }
        let mut baselines: HashMap<i64, (String, f64)> = HashMap::new();
        for row in &baseline_rows {
            if let (Ok(series_id), Ok(boot), Ok(value)) = (
                row.read_at::<i64>(0),
                row.read_at::<String>(1),
                row.read_at::<Option<f64>>(2),
            ) && let Some(value) = value
            {
                baselines.insert(series_id, (boot, value));
            }
        }
        let mut points_by_series: HashMap<i64, Vec<PointView>> = HashMap::new();
        for row in &point_rows {
            if let (Ok(series_id), Ok(point)) = (row.read_at::<i64>(0), decode_point(row, 1)) {
                points_by_series.entry(series_id).or_default().push(point);
            }
        }

        let agg = self.aggregator.lock().unwrap();
        let mut series_views = Vec::new();
        let mut points_returned = 0usize;
        for row in &series_rows {
            let Ok(series_id) = row.read_at::<i64>(0) else {
                continue;
            };
            let instrument: String = row.read_at(1).unwrap_or_default();
            let kind: String = row.read_at(2).unwrap_or_default();
            let temporality: Option<String> = row.read_at(3).unwrap_or(None);
            let unit: String = row.read_at(4).unwrap_or_default();
            let attrs_json: String = row.read_at(5).unwrap_or_default();
            let attrs: BTreeMap<String, String> =
                serde_json::from_str(&attrs_json).unwrap_or_default();
            let points = points_by_series.remove(&series_id).unwrap_or_default();
            points_returned += points.len();
            let window = window_agg(&kind, &points, baselines.get(&series_id));
            series_views.push(SeriesView {
                instrument,
                kind,
                temporality,
                unit,
                attrs,
                first_at_ms: row.read_at(6).unwrap_or(0),
                last_at_ms: row.read_at(7).unwrap_or(0),
                latest: latest_by_series.remove(&series_id),
                points,
                window,
            });
        }

        Ok(MetricsPayload {
            enabled: true,
            persistence: "sqlite_sample",
            boot_id: self.boot_id.clone(),
            generated_at_ms: end_ms,
            range: range.as_str().to_owned(),
            range_start_ms: start_ms,
            range_end_ms: end_ms,
            series: series_views,
            meta: MetricsMeta {
                series_count: series_rows.len(),
                points_returned,
                truncated,
                dropped_measurements: agg.dropped_measurements(),
                dropped_flush_batches: agg.dropped_flush_batches,
                flush_errors: agg.flush_errors,
                pending_series: agg.pending_series(),
            },
            limits: MetricsLimits {
                retention_ms: METRICS_RETENTION_MS,
                max_stored_points: MAX_STORED_POINTS,
                max_series: MAX_SERIES,
                max_series_per_instrument: MAX_SERIES_PER_INSTRUMENT,
                max_points_returned: MAX_POINTS_RETURNED,
                flush_interval_secs: FLUSH_INTERVAL_SECS,
                histogram_bounds_ms: HISTOGRAM_BOUNDS_MS.to_vec(),
            },
        })
    }

    /// Lists newest traces (root spans) with span/error counts. The caller
    /// flushes first (the handler does), so just-finished turns appear.
    pub async fn list_traces(&self, limit: usize) -> Result<TracesPayload, MetricsError> {
        let limit = limit.clamp(1, MAX_TRACES_LIMIT);
        let rows = self
            .fetch_all(
                "SELECT s.trace_id AS trace_id, s.boot_id AS boot_id, \
                        s.start_at_ms AS start_at_ms, s.end_at_ms AS end_at_ms, \
                        s.duration_ms AS duration_ms, s.outcome AS outcome, \
                        s.status_code AS status_code \
                 FROM trace_spans s WHERE s.parent_span_id IS NULL \
                 ORDER BY s.start_at_ms DESC, s.trace_id DESC LIMIT ?",
                QueryOptions::new()
                    .bind_i64(limit as i64)
                    .limit(row_limit(limit, 1_048_576)?),
            )
            .await?;
        let mut traces = Vec::new();
        for row in &rows {
            let Ok(trace_id) = row.read_at::<String>(0) else {
                continue;
            };
            if !is_trace_id(&trace_id) {
                continue;
            }
            // Per-trace counts stay exact without a second round trip per
            // row shape; the list is capped at 100, so two bounded count
            // queries per trace are acceptable here (sample store).
            let spans = self
                .count_for_trace(TRACE_SPAN_COUNT_SQL, &trace_id)
                .await?;
            let errors = self
                .count_for_trace(TRACE_ERROR_COUNT_SQL, &trace_id)
                .await?;
            traces.push(TraceSummaryView {
                trace_id,
                boot_id: row.read_at(1).unwrap_or_default(),
                start_at_ms: row.read_at(2).unwrap_or(0),
                end_at_ms: row.read_at(3).unwrap_or(0),
                duration_ms: row.read_at(4).unwrap_or(0),
                outcome: row.read_at(5).unwrap_or_default(),
                status_code: row.read_at(6).unwrap_or_default(),
                span_count: spans,
                error_count: errors,
            });
        }
        Ok(TracesPayload {
            enabled: true,
            persistence: "sqlite_sample",
            boot_id: self.boot_id.clone(),
            generated_at_ms: now_ms(),
            meta: TracesMeta {
                returned: traces.len(),
                dropped_traces: self.dropped_traces(),
                pending_traces: self.pending_trace_count(),
            },
            limits: trace_limits(),
            traces,
        })
    }

    async fn count_for_trace(&self, sql: &str, trace_id: &str) -> Result<i64, MetricsError> {
        let rows = self
            .fetch_all(
                sql,
                QueryOptions::new()
                    .bind_text(trace_id.to_owned())
                    .limit(row_limit(1, 4096)?),
            )
            .await?;
        Ok(rows
            .first()
            .and_then(|row| row.read_at::<i64>(0).ok())
            .unwrap_or(0))
    }

    /// Reads one trace in full: spans in start order (bounded), the root
    /// span's approved baggage, and linked errors. `Ok(None)` when this
    /// server recorded no such trace (unknown or fully pruned).
    pub async fn trace_detail(
        &self,
        trace_id: &str,
    ) -> Result<Option<TraceDetailPayload>, MetricsError> {
        let span_rows = self
            .fetch_all(
                "SELECT span_id, parent_span_id, name, kind, start_at_ms, end_at_ms, \
                        duration_ms, status_code, status_code_detail, outcome, baggage_json \
                 FROM trace_spans WHERE trace_id = ? \
                 ORDER BY CASE WHEN parent_span_id IS NULL THEN 0 ELSE 1 END, \
                          start_at_ms ASC, span_id ASC LIMIT ?",
                QueryOptions::new()
                    .bind_text(trace_id.to_owned())
                    .bind_i64(MAX_SPANS_RETURNED as i64)
                    .limit(row_limit(MAX_SPANS_RETURNED, 1_048_576)?),
            )
            .await?;
        if span_rows.is_empty() {
            return Ok(None);
        }
        let mut spans = Vec::new();
        let mut baggage: BTreeMap<String, String> = BTreeMap::new();
        for row in &span_rows {
            let Some(span) = decode_span(row) else {
                continue;
            };
            if span.parent_span_id.is_none() {
                // Root baggage is the trace baggage; decode defensively so
                // only the approved enum member can ever leave the store.
                baggage = approved_baggage(&span.baggage);
            }
            spans.push(span);
        }
        if spans.is_empty() {
            return Ok(None);
        }
        let errors = self.error_rows(trace_id, MAX_ERRORS_LIMIT).await?;
        Ok(Some(TraceDetailPayload {
            enabled: true,
            persistence: "sqlite_sample",
            boot_id: self.boot_id.clone(),
            generated_at_ms: now_ms(),
            trace_id: trace_id.to_owned(),
            meta: TracesMeta {
                returned: spans.len(),
                dropped_traces: self.dropped_traces(),
                pending_traces: self.pending_trace_count(),
            },
            limits: trace_limits(),
            baggage,
            spans,
            errors,
        }))
    }

    /// Lists newest error rows, optionally filtered to one trace. The
    /// caller flushes first (the handler does).
    pub async fn list_errors(
        &self,
        limit: usize,
        trace_filter: Option<&str>,
    ) -> Result<ErrorsPayload, MetricsError> {
        let limit = limit.clamp(1, MAX_ERRORS_LIMIT);
        let errors = self.error_rows_filtered(trace_filter, limit).await?;
        Ok(ErrorsPayload {
            enabled: true,
            persistence: "sqlite_sample",
            boot_id: self.boot_id.clone(),
            generated_at_ms: now_ms(),
            meta: TracesMeta {
                returned: errors.len(),
                dropped_traces: self.dropped_traces(),
                pending_traces: self.pending_trace_count(),
            },
            limits: trace_limits(),
            errors,
        })
    }

    async fn error_rows(
        &self,
        trace_id: &str,
        limit: usize,
    ) -> Result<Vec<StoredErrorView>, MetricsError> {
        self.error_rows_filtered(Some(trace_id), limit).await
    }

    async fn error_rows_filtered(
        &self,
        trace_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<StoredErrorView>, MetricsError> {
        let (sql, options) = match trace_filter {
            Some(trace_id) => (
                "SELECT id, at_ms, boot_id, code, message, route, trace_id, span_id \
                 FROM trace_errors WHERE trace_id = ? \
                 ORDER BY at_ms DESC, id DESC LIMIT ?",
                QueryOptions::new()
                    .bind_text(trace_id.to_owned())
                    .bind_i64(limit as i64)
                    .limit(row_limit(limit, 1_048_576)?),
            ),
            None => (
                "SELECT id, at_ms, boot_id, code, message, route, trace_id, span_id \
                 FROM trace_errors ORDER BY at_ms DESC, id DESC LIMIT ?",
                QueryOptions::new()
                    .bind_i64(limit as i64)
                    .limit(row_limit(limit, 1_048_576)?),
            ),
        };
        let rows = self.fetch_all(sql, options).await?;
        let mut errors = Vec::new();
        for row in &rows {
            if let Some(error) = decode_error_row(row)
                && is_trace_id(&error.trace_id)
                && is_span_id(&error.span_id)
            {
                errors.push(error);
            }
        }
        Ok(errors)
    }

    async fn fetch_all(&self, sql: &str, options: QueryOptions) -> Result<Vec<Row>, MetricsError> {
        Pool::fetch_all_async(&self.pool, sql, options)
            .await
            .map_err(|_| MetricsError::Database)
    }
}

fn row_limit(rows: usize, bytes: usize) -> Result<RowLimit, MetricsError> {
    RowLimit::new(rows, bytes).map_err(|_| MetricsError::Database)
}

fn json_param<T: Serialize>(value: Option<&T>) -> Parameter {
    value.map_or_else(
        || Parameter::null(neotales_dbapi::DbType::Text),
        |v| Parameter::text(serde_json::to_string(v).unwrap_or_else(|_| "null".to_owned())),
    )
}

/// Decodes one point row whose point columns start at `offset` (0 when the
/// series id is not selected, 1 for the query shapes above).
fn decode_point(row: &Row, offset: usize) -> Result<PointView, DbError> {
    let boot_id: Option<String> = row.read_at(offset)?;
    let start_at_ms: Option<i64> = row.read_at(offset + 1)?;
    let observed_at_ms: i64 = row.read_at(offset + 2)?;
    let value: Option<f64> = row.read_at(offset + 3)?;
    let bounds_json: Option<String> = row.read_at(offset + 4)?;
    let counts_json: Option<String> = row.read_at(offset + 5)?;
    let count: Option<i64> = row.read_at(offset + 6)?;
    let sum: Option<f64> = row.read_at(offset + 7)?;
    Ok(PointView {
        start_at_ms,
        observed_at_ms,
        boot_id: boot_id.unwrap_or_default(),
        value,
        bucket_bounds: bounds_json
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok()),
        bucket_counts: counts_json
            .as_deref()
            .and_then(|json| serde_json::from_str(json).ok()),
        count,
        sum,
    })
}

/// Keeps only the approved baggage member from a decoded baggage map: the
/// `ui.area` key with a [`UiArea`] enum value. Applied both when a span row
/// is decoded and again for the trace-level copy, so a corrupted/hand-edited
/// stored JSON can never smuggle an unapproved key or value to a client.
fn approved_baggage(map: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    match map.get("ui.area").and_then(|value| UiArea::parse(value)) {
        Some(area) => BTreeMap::from([("ui.area".to_owned(), area.as_str().to_owned())]),
        None => BTreeMap::new(),
    }
}

/// Decodes one `trace_spans` row (columns in the detail query's order).
/// Returns `None` for a row whose ids or closed-set fields do not validate,
/// so corrupt rows are skipped rather than rendered.
fn decode_span(row: &Row) -> Option<SpanView> {
    let span_id: String = row.read_at(0).ok()?;
    if !is_span_id(&span_id) {
        return None;
    }
    let parent_span_id: Option<String> = row.read_at(1).ok()?;
    if parent_span_id.as_deref().is_some_and(|id| !is_span_id(id)) {
        return None;
    }
    let name: String = row.read_at(2).ok()?;
    let kind: String = row.read_at(3).ok()?;
    if !matches!(name.as_str(), "chat.turn" | "provider.run")
        || !matches!(kind.as_str(), "server" | "client")
    {
        return None;
    }
    let status_code: String = row.read_at(7).ok()?;
    if !matches!(status_code.as_str(), "ok" | "error") {
        return None;
    }
    let outcome: String = row.read_at(9).ok()?;
    if !TERMINAL_OUTCOMES.contains(&outcome.as_str()) {
        return None;
    }
    let baggage_json: String = row.read_at(10).unwrap_or_default();
    let baggage_map: BTreeMap<String, String> =
        serde_json::from_str(&baggage_json).unwrap_or_default();
    Some(SpanView {
        span_id,
        parent_span_id,
        name,
        kind,
        start_at_ms: row.read_at(4).unwrap_or(0),
        end_at_ms: row.read_at(5).unwrap_or(0),
        duration_ms: row.read_at(6).unwrap_or(0),
        status_code,
        status_code_detail: row.read_at(8).unwrap_or(None),
        outcome,
        baggage: approved_baggage(&baggage_map),
    })
}

/// Decodes one `trace_errors` row (columns in the errors query's order).
fn decode_error_row(row: &Row) -> Option<StoredErrorView> {
    let code: String = row.read_at(3).ok()?;
    // The stored code is closed-set by CHECK; re-validate on read so a
    // hand-edited row with an unknown code is skipped, never rendered.
    if !TERMINAL_OUTCOMES.contains(&code.as_str()) || code == "ok" {
        return None;
    }
    Some(StoredErrorView {
        id: row.read_at(0).unwrap_or(0),
        at_ms: row.read_at(1).unwrap_or(0),
        boot_id: row.read_at(2).unwrap_or_default(),
        code,
        message: row.read_at(4).unwrap_or_default(),
        route: row.read_at(5).unwrap_or_default(),
        trace_id: row.read_at(6).unwrap_or_default(),
        span_id: row.read_at(7).unwrap_or_default(),
    })
}

/// Computes the window aggregate for one series from its window points
/// (and, for counters, the pre-window baseline point).
fn window_agg(kind: &str, points: &[PointView], baseline: Option<&(String, f64)>) -> WindowAgg {
    if points.is_empty() {
        return WindowAgg::default();
    }
    match kind {
        "counter" => WindowAgg {
            point_count: points.len(),
            delta: counter_window_delta(points, baseline),
            ..WindowAgg::default()
        },
        "histogram" => {
            let mut count: i64 = 0;
            let mut sum: f64 = 0.0;
            let mut buckets: Vec<i64> = vec![0; HISTOGRAM_BOUNDS_MS.len() + 1];
            for point in points {
                count += point.count.unwrap_or(0);
                sum += point.sum.unwrap_or(0.0);
                if let Some(counts) = &point.bucket_counts {
                    for (target, source) in buckets.iter_mut().zip(counts.iter()) {
                        *target += *source;
                    }
                }
            }
            WindowAgg {
                point_count: points.len(),
                delta: None,
                count: Some(count),
                sum: Some(sum),
                average_ms: (count > 0).then(|| sum / count as f64),
                bucket_counts: Some(buckets),
                bucket_bounds: Some(HISTOGRAM_BOUNDS_MS.to_vec()),
            }
        }
        _ => WindowAgg {
            point_count: points.len(),
            ..WindowAgg::default()
        },
    }
}

/// Counter increase across a window, summed per boot segment.
///
/// Cumulative counters reset at each boot. For the first segment, the
/// baseline is the last same-boot point before the window when one exists;
/// otherwise the segment's boot began inside the window (its cumulative
/// started at 0), so the baseline is 0. Later segments always baseline at
/// 0. Segment contributions are clamped at zero; within a boot the stored
/// values are monotonic by construction.
pub fn counter_window_delta(points: &[PointView], baseline: Option<&(String, f64)>) -> Option<f64> {
    if points.is_empty() {
        return None;
    }
    let mut total = 0.0f64;
    let mut segments: Vec<(String, f64)> = Vec::new(); // (boot, last value)
    for point in points {
        let value = point.value?;
        match segments.last_mut() {
            Some((boot, last)) if *boot == point.boot_id => *last = value,
            _ => segments.push((point.boot_id.clone(), value)),
        }
    }
    for (index, (boot, last)) in segments.iter().enumerate() {
        let base = if index == 0 {
            match baseline {
                Some((base_boot, base_value)) if *base_boot == *boot => *base_value,
                _ => 0.0,
            }
        } else {
            0.0
        };
        total += (*last - base).max(0.0);
    }
    Some(total)
}

/// Parses the metrics query string: only `range` is accepted (unknown keys
/// and duplicates are field errors, like every other query here).
fn parse_range_query(query: Option<&str>) -> Result<MetricsRange, FieldErrors> {
    let mut errors = FieldErrors::new();
    let mut range = MetricsRange::Day;
    let mut seen_range = false;
    let Some(query) = query.filter(|q| !q.is_empty()) else {
        return Ok(range);
    };
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = security::percent_decode(raw_key).unwrap_or_else(|| raw_key.to_owned());
        if key != "range" {
            errors.add(key, MSG_UNKNOWN_FIELD);
            continue;
        }
        if seen_range {
            errors.add("range", MSG_DUPLICATE_FIELD);
            continue;
        }
        seen_range = true;
        let decoded = security::percent_decode(raw_value).unwrap_or_default();
        match MetricsRange::parse(decoded.trim()) {
            Some(parsed) => range = parsed,
            None => errors.add("range", "must be one of 1h, 6h, 24h or 7d"),
        }
    }
    if errors.is_empty() {
        Ok(range)
    } else {
        Err(errors)
    }
}

/// `GET /api/observability/metrics?range=<1h|6h|24h|7d>` — persisted
/// application metrics for the window.
///
/// Guarded exactly like the other observability reads (loopback Host,
/// Origin-when-present, server-issued session). Observability disabled
/// answers `503 obs_disabled`; observability on but metrics off answers
/// `503 metrics_disabled`. The read first samples the live gauges and
/// flushes pending measurements, so it includes everything recorded so
/// far; the flush is internal persistence of already-recorded values, not
/// a client mutation. Unknown/duplicate query keys and bad ranges are
/// `400 invalid_request` field errors; a database failure is a generic
/// `503 metrics_unavailable`.
pub async fn metrics_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if let Err(response) = observability::check_host(&state, &headers, trace)
        .and_then(|()| observability::check_origin_if_present(&state, &headers, trace))
    {
        return response;
    }
    let obs = match observability::require_enabled(&state, trace) {
        Ok(obs) => obs,
        Err(response) => return response,
    };
    if let Err(response) = observability::check_session(&obs, &headers, trace) {
        return response;
    }
    let range = match parse_range_query(request.uri().query()) {
        Ok(range) => range,
        Err(errors) => {
            return api::invalid_request_response(trace, &InvalidRequest::Fields(errors));
        }
    };
    let Some(store) = state.metrics() else {
        return api::json_error(
            trace,
            StatusCode::SERVICE_UNAVAILABLE,
            "metrics_disabled",
            "Metrics are not enabled on this server.",
        );
    };
    state.ensure_metrics_flush_task();
    store.sample_gauges(&state);
    let _ = store.flush().await;
    match store.query(range).await {
        Ok(payload) => {
            let value = serde_json::to_value(payload).unwrap_or(JsonValue::Null);
            observability::json_success(&trace_id, value, StatusCode::OK)
        }
        Err(_) => api::json_error(
            trace,
            StatusCode::SERVICE_UNAVAILABLE,
            "metrics_unavailable",
            "Metrics are unavailable.",
        ),
    }
}

/// Shared guard for the persisted-store reads (metrics/traces/errors):
/// loopback Host, Origin-when-present, observability enabled, session
/// valid, and the store attached. Observability off answers
/// `503 obs_disabled`; store off answers `503 metrics_disabled` (one gate,
/// one code — traces and errors ride the same opt-in store as metrics).
fn require_store(
    state: &ServiceState,
    headers: &laravel::axum::http::HeaderMap,
    trace: Option<&str>,
) -> Result<Arc<MetricsStore>, HttpResponse<Body>> {
    observability::check_host(state, headers, trace)
        .and_then(|()| observability::check_origin_if_present(state, headers, trace))?;
    let obs = observability::require_enabled(state, trace)?;
    observability::check_session(&obs, headers, trace)?;
    state.metrics().ok_or_else(|| {
        api::json_error(
            trace,
            StatusCode::SERVICE_UNAVAILABLE,
            "metrics_disabled",
            "Metrics are not enabled on this server.",
        )
    })
}

fn store_unavailable(trace: Option<&str>) -> HttpResponse<Body> {
    api::json_error(
        trace,
        StatusCode::SERVICE_UNAVAILABLE,
        "metrics_unavailable",
        "Metrics are unavailable.",
    )
}

/// Parses a trace/error list query: `limit` (1–100, default 50) and, where
/// allowed, a `trace_id` filter. Unknown keys and duplicates are field
/// errors, like every other query here; values are never echoed.
fn parse_trace_query(
    query: Option<&str>,
    allow_limit: bool,
    allow_trace_id: bool,
) -> Result<(usize, Option<String>), FieldErrors> {
    let mut errors = FieldErrors::new();
    let mut limit = DEFAULT_TRACES_LIMIT;
    let mut trace_id: Option<String> = None;
    let mut seen_limit = false;
    let mut seen_trace = false;
    let Some(query) = query.filter(|q| !q.is_empty()) else {
        return Ok((limit, trace_id));
    };
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = security::percent_decode(raw_key).unwrap_or_else(|| raw_key.to_owned());
        match key.as_str() {
            "limit" if allow_limit => {
                if seen_limit {
                    errors.add("limit", MSG_DUPLICATE_FIELD);
                    continue;
                }
                seen_limit = true;
                let decoded = security::percent_decode(raw_value).unwrap_or_default();
                match decoded.trim().parse::<usize>() {
                    Ok(value) if (1..=MAX_TRACES_LIMIT).contains(&value) => limit = value,
                    _ => errors.add("limit", "must be between 1 and 100"),
                }
            }
            "trace_id" if allow_trace_id => {
                if seen_trace {
                    errors.add("trace_id", MSG_DUPLICATE_FIELD);
                    continue;
                }
                seen_trace = true;
                let decoded = security::percent_decode(raw_value).unwrap_or_default();
                let decoded = decoded.trim().to_owned();
                if is_trace_id(&decoded) {
                    trace_id = Some(decoded);
                } else {
                    errors.add("trace_id", "must be a 32-character lowercase hex trace id");
                }
            }
            _ => errors.add(key, MSG_UNKNOWN_FIELD),
        }
    }
    if errors.is_empty() {
        Ok((limit, trace_id))
    } else {
        Err(errors)
    }
}

fn invalid_query(trace: Option<&str>, errors: &FieldErrors) -> HttpResponse<Body> {
    api::invalid_request_response(trace, &InvalidRequest::Fields(errors.clone()))
}

/// `GET /api/observability/traces?limit=<1..100>` — newest traces recorded
/// by this server (root spans), newest first. Session-guarded like every
/// persisted read; the read flushes pending traces first so a turn that
/// just finished is already listed.
pub async fn traces_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    let store = match require_store(&state, &headers, trace) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let (limit, _) = match parse_trace_query(request.uri().query(), true, false) {
        Ok(parsed) => parsed,
        Err(errors) => return invalid_query(trace, &errors),
    };
    let _ = store.flush().await;
    match store.list_traces(limit).await {
        Ok(payload) => {
            let value = serde_json::to_value(payload).unwrap_or(JsonValue::Null);
            observability::json_success(&trace_id, value, StatusCode::OK)
        }
        Err(_) => store_unavailable(trace),
    }
}

/// `GET /api/observability/traces/<trace_id>` — one recorded trace: spans
/// in start order, the approved baggage, and linked errors. A malformed id
/// is a `400` field error; a well-formed id this server never recorded (or
/// has pruned) is `404 trace_not_found`. The id is only ever *looked up* —
/// it is never adopted as the correlation id of new work.
pub async fn trace_detail_handler(
    state: Arc<ServiceState>,
    request: AxumRequest,
) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    let store = match require_store(&state, &headers, trace) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let path = request.uri().path().to_owned();
    let segment = path
        .rsplit_once("/api/observability/traces/")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    if let Err(errors) = parse_trace_query(request.uri().query(), false, false) {
        return invalid_query(trace, &errors);
    }
    let decoded = security::percent_decode(segment).unwrap_or_default();
    if segment.contains('/') || !is_trace_id(&decoded) {
        let mut errors = FieldErrors::new();
        errors.add("trace_id", "must be a 32-character lowercase hex trace id");
        return invalid_query(trace, &errors);
    }
    let _ = store.flush().await;
    match store.trace_detail(&decoded).await {
        Ok(Some(payload)) => {
            let value = serde_json::to_value(payload).unwrap_or(JsonValue::Null);
            observability::json_success(&trace_id, value, StatusCode::OK)
        }
        Ok(None) => api::json_error(
            trace,
            StatusCode::NOT_FOUND,
            "trace_not_found",
            "Trace not found.",
        ),
        Err(_) => store_unavailable(trace),
    }
}

/// `GET /api/observability/errors?limit=<1..100>&trace_id=<32 hex>` —
/// newest recorded turn errors, optionally filtered to one trace.
pub async fn errors_handler(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    let store = match require_store(&state, &headers, trace) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let (limit, trace_filter) = match parse_trace_query(request.uri().query(), true, true) {
        Ok(parsed) => parsed,
        Err(errors) => return invalid_query(trace, &errors),
    };
    let _ = store.flush().await;
    match store.list_errors(limit, trace_filter.as_deref()).await {
        Ok(payload) => {
            let value = serde_json::to_value(payload).unwrap_or(JsonValue::Null);
            observability::json_success(&trace_id, value, StatusCode::OK)
        }
        Err(_) => store_unavailable(trace),
    }
}

/// Whether the metrics route is enabled on this state (for status).
pub(crate) fn metrics_enabled(state: &ServiceState) -> bool {
    state.metrics().is_some()
}

#[cfg(test)]
mod tests {
    // Unit tests, permitted case (§ Testing: integration first): exact
    // assertions on pure aggregator/window logic whose branches (caps,
    // per-boot delta segments, bucket boundaries) HTTP traffic cannot
    // reach with the closed outcome allowlist. Persistence, restart, and
    // HTTP behaviour are covered end-to-end in
    // `tests/metrics_http.rs`.

    use super::*;

    fn point(boot: &str, value: f64) -> PointView {
        PointView {
            start_at_ms: None,
            observed_at_ms: 0,
            boot_id: boot.to_owned(),
            value: Some(value),
            bucket_bounds: None,
            bucket_counts: None,
            count: None,
            sum: None,
        }
    }

    #[test]
    fn counter_window_delta_segments_per_boot() {
        // Same boot, with a same-boot baseline before the window.
        let points = vec![point("boot-a", 10.0), point("boot-a", 25.0)];
        let baseline = ("boot-a".to_owned(), 4.0);
        assert_eq!(counter_window_delta(&points, Some(&baseline)), Some(21.0));
        // Same boot, no baseline (boot began inside the window).
        assert_eq!(counter_window_delta(&points, None), Some(25.0));
        // Restart inside the window: the new boot baselines at 0, and a
        // stale-boot baseline is ignored for the new segment.
        let points = vec![
            point("boot-a", 10.0),
            point("boot-a", 25.0),
            point("boot-b", 3.0),
            point("boot-b", 7.0),
        ];
        assert_eq!(counter_window_delta(&points, Some(&baseline)), Some(28.0));
        let stale = ("boot-z".to_owned(), 99.0);
        assert_eq!(counter_window_delta(&points, Some(&stale)), Some(32.0));
        // Empty window is "no data", never zero.
        assert_eq!(counter_window_delta(&[], None), None);
        // A real zero increase stays a real zero.
        let flat = vec![point("boot-a", 5.0), point("boot-a", 5.0)];
        let base = ("boot-a".to_owned(), 5.0);
        assert_eq!(counter_window_delta(&flat, Some(&base)), Some(0.0));
    }

    #[test]
    fn aggregator_enforces_allowlist_and_cardinality() {
        let mut agg = Aggregator::with_caps(3, 2);
        agg.record_counter("chat.turns", &[("outcome", "ok")], 1.0);
        agg.record_counter("chat.turns", &[("outcome", "ok")], 2.0);
        agg.record_counter("chat.turns", &[("outcome", "timeout")], 1.0);
        // Third distinct series of chat.turns exceeds the per-instrument cap.
        agg.record_counter("chat.turns", &[("outcome", "cancelled")], 1.0);
        // Invalid: unknown instrument, unknown value, missing required
        // attribute, non-positive delta, wrong-kind instrument.
        agg.record_counter("chat.unknown", &[], 1.0);
        agg.record_counter("chat.turns", &[("outcome", "explode")], 1.0);
        agg.record_counter("chat.turns", &[], 1.0);
        agg.record_counter("chat.turns", &[("outcome", "ok")], 0.0);
        agg.record_gauge("chat.turns", &[("outcome", "ok")], 1.0);
        agg.record_histogram("chat.turn.duration", &[("outcome", "ok")], -1.0);
        assert_eq!(agg.map.len(), 2);
        assert_eq!(agg.dropped_cardinality, 1);
        assert_eq!(agg.dropped_invalid, 6);
        let ok_key = agg
            .map
            .keys()
            .find(|k| k.attrs.get("outcome").map(String::as_str) == Some("ok"))
            .unwrap();
        assert_eq!(agg.map[ok_key].cumulative, 3.0);
    }

    #[test]
    fn histogram_buckets_align_with_bounds_plus_infinity() {
        let mut agg = Aggregator::default();
        for value in [0.0, 5.0, 5.1, 100.0, 100.1, 9_999.0] {
            agg.record_histogram("chat.turn.duration", &[("outcome", "ok")], value);
        }
        let key = agg.map.keys().next().unwrap();
        let state = &agg.map[key];
        // <=5: [0,5]; <=10: [5.1]; <=100: [100]; <=250: [100.1]; +Inf: [9999]
        assert_eq!(state.hist_counts, vec![2, 1, 0, 0, 1, 1, 0, 0, 0, 0, 1]);
        assert_eq!(state.hist_count, 6);
        assert!((state.hist_sum - 10_209.2).abs() < 1e-9);
    }

    #[test]
    fn range_parse_and_unknown_query_keys_are_bounded() {
        assert_eq!(MetricsRange::parse("1h"), Some(MetricsRange::Hour));
        assert_eq!(MetricsRange::parse("7d"), Some(MetricsRange::Week));
        assert_eq!(MetricsRange::parse("30d"), None);
        assert_eq!(parse_range_query(None).unwrap(), MetricsRange::Day);
        assert_eq!(
            parse_range_query(Some("range=6h")).unwrap(),
            MetricsRange::SixHours
        );
        let errors = parse_range_query(Some("range=6h&range=1h&since_ms=1")).unwrap_err();
        let json = errors.to_json();
        assert_eq!(json["range"][0], "duplicate field");
        assert_eq!(json["since_ms"][0], "unknown field");
        let errors = parse_range_query(Some("range=month")).unwrap_err();
        assert_eq!(
            errors.to_json()["range"][0],
            "must be one of 1h, 6h, 24h or 7d"
        );
    }

    #[tokio::test]
    async fn flush_prunes_points_older_than_the_retention_bound() {
        // Unit test, permitted case: seeding an aged point requires writing
        // the store directly (the public recorder always stamps now), and
        // the prune itself is then exercised through the public flush.
        let store = MetricsStore::open_async(":memory:", "a".repeat(32))
            .await
            .unwrap();
        store.record_counter("chat.turns", &[("outcome", "ok")], 1.0);
        assert_eq!(store.flush().await.written, 1);
        let aged = now_ms() - METRICS_RETENTION_MS - 1_000;
        let mut session = store.pool.acquire_async().await.unwrap();
        session
            .execute_async(
                "UPDATE metric_points SET observed_at_ms = ?",
                QueryOptions::new().bind_i64(aged),
            )
            .await
            .unwrap();
        drop(session);
        // The next flush prunes the aged point and stores the fresh one.
        store.record_counter("chat.turns", &[("outcome", "ok")], 1.0);
        assert_eq!(store.flush().await.written, 1);
        let payload = store.query(MetricsRange::Week).await.unwrap();
        let ok_series = payload
            .series
            .iter()
            .find(|entry| entry.instrument == "chat.turns")
            .expect("series survives pruning of its old point");
        assert_eq!(ok_series.points.len(), 1);
        assert_eq!(ok_series.points[0].value, Some(2.0));
        assert!(ok_series.points[0].observed_at_ms >= now_ms() - 60_000);
    }

    fn completed_trace(
        trace_seed: u128,
        root_seed: u64,
        child_seed: u64,
        outcome: &'static str,
    ) -> CompletedTrace {
        // Timestamps sit just behind now so the flush's retention prune
        // (7-day bound) never removes a fixture recorded as fresh.
        let base = now_ms() - 1_000;
        CompletedTrace {
            trace_id: format!("{trace_seed:032x}"),
            root_span_id: format!("{root_seed:016x}"),
            child_span_id: format!("{child_seed:016x}"),
            baggage: Some(UiArea::Chat),
            outcome,
            root_start_ms: base,
            child_start_ms: base + 10,
            end_at_ms: base + 110,
        }
    }

    // Unit test, permitted case (§ Testing: integration first): the baggage
    // parser is a pure boundary function whose wholesale-drop branches
    // (duplicate members, unknown keys, oversize) HTTP callers can only
    // reach one header at a time; the HTTP surface is covered end-to-end
    // in `tests/traces_http.rs`.
    #[test]
    fn baggage_header_keeps_only_the_typed_ui_area_enum() {
        assert_eq!(
            parse_baggage_header(Some("ui.area=chat")),
            Some(UiArea::Chat)
        );
        assert_eq!(
            parse_baggage_header(Some("  ui.area = workspace ")),
            Some(UiArea::Workspace)
        );
        assert_eq!(
            parse_baggage_header(Some("ui.area=diagnostics")),
            Some(UiArea::Diagnostics)
        );
        // Absent or empty: no baggage.
        assert_eq!(parse_baggage_header(None), None);
        assert_eq!(parse_baggage_header(Some("")), None);
        assert_eq!(parse_baggage_header(Some("   ")), None);
        // Values outside the enum never persist (and never fail loudly here:
        // the whole header is dropped).
        assert_eq!(parse_baggage_header(Some("ui.area=secret-value")), None);
        assert_eq!(parse_baggage_header(Some("ui.area=CHAT")), None);
        // Any other key — identifiers included — drops the whole header.
        assert_eq!(
            parse_baggage_header(Some("ui.area=chat, tenant=acme")),
            None
        );
        assert_eq!(parse_baggage_header(Some("session=abc123")), None);
        // Duplicate, malformed, and oversize headers drop wholesale.
        assert_eq!(
            parse_baggage_header(Some("ui.area=chat, ui.area=workspace")),
            None
        );
        assert_eq!(parse_baggage_header(Some("ui.area")), None);
        assert_eq!(parse_baggage_header(Some("ui.area=")), None);
        assert_eq!(
            parse_baggage_header(Some("a=1,b=2,c=3,d=4,ui.area=chat")),
            None
        );
        let long = format!("ui.area={}", "x".repeat(300));
        assert_eq!(parse_baggage_header(Some(&long)), None);
    }

    #[tokio::test]
    async fn recorded_traces_flush_and_read_back_with_correlated_error() {
        let store = MetricsStore::open_async(":memory:", "a".repeat(32))
            .await
            .unwrap();
        store.record_trace(completed_trace(1, 11, 12, "ok"));
        store.record_trace(completed_trace(2, 21, 22, "timeout"));
        assert_eq!(store.pending_trace_count(), 2);
        let outcome = store.flush().await;
        assert_eq!(outcome.written, 2);
        assert_eq!(store.pending_trace_count(), 0);

        let list = store.list_traces(10).await.unwrap();
        assert_eq!(list.traces.len(), 2);
        // Same start: trace_id DESC is the deterministic tiebreak.
        assert_eq!(list.traces[0].outcome, "timeout");
        assert_eq!(list.traces[0].span_count, 2);
        assert_eq!(list.traces[0].error_count, 1);
        assert_eq!(list.traces[1].outcome, "ok");
        assert_eq!(list.traces[1].error_count, 0);

        let detail = store
            .trace_detail(&format!("{:032x}", 2))
            .await
            .unwrap()
            .expect("recorded trace exists");
        assert_eq!(
            detail.baggage.get("ui.area").map(String::as_str),
            Some("chat")
        );
        assert_eq!(detail.spans.len(), 2);
        let root = &detail.spans[0];
        assert_eq!(root.name, "chat.turn");
        assert_eq!(root.kind, "server");
        assert_eq!(root.parent_span_id, None);
        assert_eq!(root.duration_ms, 110);
        assert_eq!(root.status_code, "error");
        assert_eq!(root.status_code_detail.as_deref(), Some("timeout"));
        let child = &detail.spans[1];
        assert_eq!(child.name, "provider.run");
        assert_eq!(child.parent_span_id.as_deref(), Some(root.span_id.as_str()));
        assert_eq!(child.duration_ms, 100);
        assert_eq!(detail.errors.len(), 1);
        assert_eq!(detail.errors[0].code, "timeout");
        assert_eq!(detail.errors[0].message, "The request timed out.");
        assert_eq!(detail.errors[0].route, "/api/chat/turns");
        assert_eq!(detail.errors[0].span_id, root.span_id);

        let errors = store.list_errors(10, None).await.unwrap();
        assert_eq!(errors.errors.len(), 1);
        assert_eq!(errors.errors[0].code, "timeout");
        let filtered = store
            .list_errors(10, Some(&format!("{:032x}", 1)))
            .await
            .unwrap();
        assert_eq!(filtered.errors.len(), 0);

        // Unknown (well-formed) trace reads as absent, not as an error.
        assert!(
            store
                .trace_detail(&format!("{:032x}", 99))
                .await
                .unwrap()
                .is_none()
        );

        // A second flush with nothing pending writes nothing (no duplicate
        // span or error rows from the queue side).
        assert_eq!(store.flush().await.written, 0);
        let again = store.list_traces(10).await.unwrap();
        assert_eq!(again.traces[0].span_count, 2);
        assert_eq!(again.traces[0].error_count, 1);
    }

    #[tokio::test]
    async fn invalid_completed_traces_are_dropped_and_counted() {
        // Unit test, permitted case: recorder validation branches (id
        // shapes, outcome allowlist, timestamp order) are exact assertions
        // on a pure gate; HTTP-level recording is covered end-to-end.
        let store = MetricsStore::open_async(":memory:", "a".repeat(32))
            .await
            .unwrap();
        // Inbound-style ids are never recorded: uppercase trace id.
        let mut bad = completed_trace(1, 11, 12, "ok");
        bad.trace_id = "A".repeat(32);
        store.record_trace(bad);
        // Unknown outcome code.
        store.record_trace(completed_trace(2, 21, 22, "explode"));
        // End before child start.
        let mut bad_time = completed_trace(3, 31, 32, "ok");
        bad_time.end_at_ms = 5;
        store.record_trace(bad_time);
        // Root and child span ids collide.
        store.record_trace(completed_trace(4, 41, 41, "ok"));
        assert_eq!(store.dropped_traces(), 4);
        assert_eq!(store.pending_trace_count(), 0);
        assert_eq!(store.flush().await.written, 0);
        assert!(store.list_traces(10).await.unwrap().traces.is_empty());
    }

    #[tokio::test]
    async fn flush_prunes_trace_rows_older_than_the_retention_bound() {
        // Unit test, permitted case (as with the points prune above):
        // ageing stored rows requires writing the store directly.
        let store = MetricsStore::open_async(":memory:", "a".repeat(32))
            .await
            .unwrap();
        let now = now_ms();
        // Record one trace, flush it, then age its stored rows directly
        // (the recorder always stamps now); the next flush must prune
        // them while keeping a fresh trace recorded in the same flush.
        store.record_trace(completed_trace(1, 11, 12, "provider_error"));
        assert_eq!(store.flush().await.written, 1);
        assert_eq!(store.list_errors(10, None).await.unwrap().errors.len(), 1);
        let aged = now - METRICS_RETENTION_MS - 1_000;
        let mut session = store.pool.acquire_async().await.unwrap();
        session
            .execute_async(
                "UPDATE trace_spans SET start_at_ms = ?, end_at_ms = ?",
                QueryOptions::new().bind_i64(aged).bind_i64(aged + 100),
            )
            .await
            .unwrap();
        session
            .execute_async(
                "UPDATE trace_errors SET at_ms = ?",
                QueryOptions::new().bind_i64(aged + 100),
            )
            .await
            .unwrap();
        drop(session);

        let mut fresh = completed_trace(2, 21, 22, "ok");
        fresh.root_start_ms = now;
        fresh.child_start_ms = now;
        fresh.end_at_ms = now + 5;
        store.record_trace(fresh);
        assert_eq!(store.flush().await.written, 1);
        let list = store.list_traces(10).await.unwrap();
        assert_eq!(list.traces.len(), 1, "aged trace pruned on flush");
        assert_eq!(list.traces[0].trace_id, format!("{:032x}", 2));
        assert!(store.list_errors(10, None).await.unwrap().errors.is_empty());
    }

    #[tokio::test]
    async fn v1_only_database_upgrades_in_place_and_keeps_its_points() {
        // Builds a database exactly as the v1-only code did (v1 migration
        // under the unchanged module fingerprint, one counter point), then
        // opens it with the current store: v2 must apply additively and
        // the v1 point must survive untouched.
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root =
            std::env::temp_dir().join(format!("vaelstan-v1-upgrade-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let db_path = root.join("metrics.sqlite");
        let boot_one = "a".repeat(32);
        {
            let pool = SqlitePoolProvider::connect(
                SqliteConfig::new(&db_path)
                    .busy_timeout(Duration::from_secs(5))
                    .max_connections(1),
            )
            .await
            .unwrap();
            let migration = Migration::new(
                1,
                "create_metric_tables",
                MIGRATION_V1,
                Some(MIGRATION_V1_DOWN.to_owned()),
            )
            .unwrap();
            let migrations = Migrations::new(vec![migration]).unwrap();
            let backend = SqliteBackend::new(LEDGER_TABLE, 5_000).unwrap();
            backend
                .up_with_pool(
                    &pool,
                    METRICS_MODULE,
                    &migrations,
                    METRICS_FINGERPRINT,
                    &MANAGED_OBJECTS[..3],
                )
                .await
                .unwrap();
            let mut session = pool.acquire_async().await.unwrap();
            session
                .execute_async(
                    "INSERT INTO metric_series \
                     (instrument, kind, temporality, unit, attrs_json, first_at_ms, last_at_ms, last_value) \
                     VALUES ('chat.turns', 'counter', 'cumulative', '1', '{\"outcome\":\"ok\"}', ?, ?, 3.0)",
                    QueryOptions::new().bind_i64(now_ms()).bind_i64(now_ms()),
                )
                .await
                .unwrap();
            session
                .execute_async(
                    "INSERT INTO metric_points \
                     (series_id, boot_id, start_at_ms, observed_at_ms, value) \
                     VALUES (1, ?, NULL, ?, 3.0)",
                    QueryOptions::new()
                        .bind_text(boot_one.clone())
                        .bind_i64(now_ms()),
                )
                .await
                .unwrap();
        }
        let store = MetricsStore::open_async(db_path.clone(), "b".repeat(32))
            .await
            .expect("v1 database upgrades to v2 in place");
        let payload = store.query(MetricsRange::Week).await.unwrap();
        let ok_series = payload
            .series
            .iter()
            .find(|entry| entry.instrument == "chat.turns")
            .expect("v1 series survives the upgrade");
        assert_eq!(ok_series.latest.as_ref().unwrap().value, Some(3.0));
        assert_eq!(ok_series.latest.as_ref().unwrap().boot_id, boot_one);
        // The new tables exist and are empty; recording works immediately.
        assert!(store.list_traces(10).await.unwrap().traces.is_empty());
        store.record_trace(completed_trace(7, 71, 72, "ok"));
        assert_eq!(store.flush().await.written, 1);
        assert_eq!(store.list_traces(10).await.unwrap().traces.len(), 1);
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn open_rejects_bad_boot_ids_without_leaking_the_path() {
        let err = MetricsStore::open_async(":memory:", "NOT HEX!")
            .await
            .err()
            .unwrap();
        assert!(matches!(err, MetricsError::Configuration));
        let err =
            MetricsStore::open_async("/definitely/not/a/real/dir/metrics.sqlite", "a".repeat(32))
                .await
                .err()
                .unwrap();
        let rendered = format!("{err}");
        assert!(!rendered.contains("/definitely"), "{rendered}");
        assert!(!rendered.contains("metrics.sqlite"), "{rendered}");
    }
}
