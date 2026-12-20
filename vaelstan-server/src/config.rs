//! Operator configuration and fixed limits for the local chat server.
//!
//! Everything in this module is operator-side configuration. The browser can
//! never choose a provider, model, agent, session, working directory, or tool
//! setting: those are fixed in code or come from this process's environment.
//!
//! [`MODEL`] and [`AGENT`] are deliberately not configurable. The sample pins
//! exactly one model (`opencode-go/muse-ember-1.1`) with no fallback, and one
//! local deny-all agent definition (see [`AGENT_FILE`]).

use std::path::PathBuf;
use std::time::Duration;

/// The one provider model a chat turn may use. There is no fallback.
pub const MODEL: &str = "opencode-go/muse-ember-1.1";

/// The name of the deny-all OpenCode agent seeded into every conversation
/// working directory.
pub const AGENT: &str = "chat";

/// The deny-all agent definition seeded as
/// `.opencode/agents/chat.md` inside each per-conversation scratch working
/// directory. The single `*`/`*` deny rule must be the last matching rule for
/// OpenCode's last-match-wins permission semantics; startup verification
/// re-checks the merged result and refuses to serve otherwise.
pub const AGENT_FILE: &str = "\
---
description: Local coding chat sample. Answer in plain text only.
mode: primary
permissions:
  - action: \"*\"
    resource: \"*\"
    effect: deny
---
You are a chat assistant. Reply in text only. Tools are denied; never attempt to use tools.
";

/// Largest accepted request body for `POST /api/chat/turns`, in bytes.
pub const MAX_BODY_BYTES: usize = 32_768;
/// Largest accepted prompt text, in bytes (UTF-8).
pub const MAX_PROMPT_BYTES: usize = 8_000;
/// Largest accepted `turn_id`, in characters.
pub const MAX_TURN_ID_CHARS: usize = 128;
/// Largest accepted single provider output line, in bytes.
pub const MAX_PROVIDER_LINE_BYTES: usize = 1_048_576;
/// Largest total assistant text accepted for one turn, in bytes.
pub const MAX_OUTPUT_BYTES: usize = 65_536;
/// Maximum conversations kept in memory at once.
pub const MAX_CONVERSATIONS: usize = 32;
/// Maximum turn records retained per conversation (for duplicate replay).
pub const MAX_TURNS_RETAINED: usize = 32;
/// Maximum provider turns running at once across all conversations.
pub const MAX_CONCURRENT_TURNS: usize = 2;
/// Idle lifetime of a conversation before it may be evicted, in seconds.
pub const CONVERSATION_TTL_SECS: u64 = 3_600;
/// Default per-turn provider deadline, in seconds.
pub const DEFAULT_TURN_TIMEOUT_SECS: u64 = 120;
/// Shortest accepted operator-configured per-turn deadline, in seconds.
pub const MIN_TURN_TIMEOUT_SECS: u64 = 1;
/// Longest accepted operator-configured per-turn deadline, in seconds.
pub const MAX_TURN_TIMEOUT_SECS: u64 = 600;
/// Default loopback port.
pub const DEFAULT_PORT: u16 = 8_000;
/// Name of the HttpOnly cookie binding a conversation to its browser.
pub const BINDING_COOKIE: &str = "vaelstan-chat";
/// Response header carrying a newly created conversation id.
pub const CONVERSATION_HEADER: &str = "x-chat-conversation";
/// Response header carrying the server-generated per-request trace id
/// (32 lowercase hex characters). The same value appears as `trace_id` in
/// pre-stream error bodies and in every SSE event payload of a turn.
pub const TRACE_ID_HEADER: &str = "x-trace-id";
/// Minimum delay, in seconds (the `Retry-After` header value), a client
/// must wait before retrying a request refused for capacity (`429`
/// `too_many_active_turns` / `503` `conversation_limit`). Such refusals
/// never consume the `turn_id` and never create a conversation, so the
/// retry may reuse the same `turn_id`.
pub const RETRY_AFTER_SECS: u64 = 1;

/// Which provider a turn talks to. `Fake` exists for offline tests and the
/// local smoke run only; the server refuses to start in fake mode unless the
/// operator explicitly asks for it, and warns on stderr when it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderKind {
    /// The real local OpenCode CLI, invoked as
    /// `opencode run --standalone --format json --model <MODEL> --agent chat`.
    Opencode {
        /// Path (or `PATH` name) of the OpenCode executable.
        bin: PathBuf,
    },
    /// An offline fake provider executable used only by tests and smoke runs.
    /// It must speak the same newline-delimited JSON event protocol.
    Fake {
        /// Path of the fake provider executable.
        bin: PathBuf,
    },
}

/// Opt-in persisted application metrics configuration (see
/// [`crate::metrics`]). Constructed only from the operator environment in
/// `main` (or directly by tests, which may use `:memory:`): the browser can
/// never choose the database path. `main` requires an explicit absolute path
/// outside the served UI tree and requires log streaming to also be enabled
/// (metrics ride the observability session guards).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetricsConfig {
    /// SQLite database file path (created when absent; its parent directory
    /// must already exist). Never logged or returned to the browser.
    pub db_path: PathBuf,
}

/// Complete server configuration, built from the operator environment in
/// `main` or directly by tests. Never populated from request data.
#[derive(Debug, Clone)]
pub struct ChatConfig {
    /// Loopback port the server binds and validates `Host`/`Origin` against.
    pub port: u16,
    /// Canonical directory holding the built web UI (`ui/build`).
    pub ui_dir: PathBuf,
    /// Root under which one scratch working directory per conversation is
    /// created. Canonical and outside the served UI tree.
    pub scratch_root: PathBuf,
    /// Provider selection.
    pub provider: ProviderKind,
    /// Per-turn provider deadline.
    pub turn_timeout: Duration,
    /// Idle lifetime of a conversation. The lookup path enforces it: a
    /// conversation idle longer than this is evicted and reads as not
    /// found, unless a turn is currently running in it.
    pub conversation_ttl: Duration,
    /// Whether opt-in local log streaming (`/api/observability/*`) is
    /// enabled. Disabled servers answer `503 obs_disabled` and create no
    /// observability state.
    pub obs_enabled: bool,
    /// Initial server-side capture level for log streaming (distinct from
    /// any client-side viewer filter; changeable at runtime through the
    /// session-guarded level route).
    pub obs_capture_level: crate::observability::CaptureLevel,
    /// Opt-in persisted metrics (`/api/observability/metrics`). `None` (the
    /// default) means the metrics route answers `503 metrics_disabled` (or
    /// `503 obs_disabled` when observability itself is off) and no database
    /// file is touched. Attaching the opened store is separate:
    /// `ServiceState::new` leaves the slot empty and `main`/tests call
    /// `attach_metrics` after the async open + migration succeeds.
    pub metrics: Option<MetricsConfig>,
}

impl ChatConfig {
    /// Whether the configured provider is the test-only fake.
    pub fn is_fake(&self) -> bool {
        matches!(self.provider, ProviderKind::Fake { .. })
    }
}
