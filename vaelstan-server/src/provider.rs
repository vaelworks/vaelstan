//! Provider subprocess management and OpenCode NDJSON normalisation.
//!
//! A turn spawns exactly one child process (no shell, argument array only),
//! writes the prompt to its stdin, and streams its stdout line by line. The
//! child is owned by the producer; dropping the producer (client disconnect)
//! kills it via `kill_on_drop`, and every other abnormal exit path kills and
//! reaps it explicitly. Stderr is drained to a sink and never logged or
//! forwarded — provider diagnostics can contain prompts or credentials.
//!
//! OpenCode output (`opencode run --format json`) is newline-delimited JSON
//! with a `type` discriminator: `step_start`, `text`, `tool_use`,
//! `step_finish`, and `error`. Only `text` parts become browser `delta`
//! events; `tool_use` and step events are consumed silently (the deny-all
//! agent should never produce tool calls, and tool payloads must never reach
//! the browser), and `error` becomes one generic browser `error` event.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use laravel::http::Json;
use laravel::http::sse::{Event, Sender};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{Instant, timeout};

use crate::config::{AGENT, MAX_OUTPUT_BYTES, MAX_PROVIDER_LINE_BYTES, MODEL, ProviderKind};
use crate::state::{ServiceState, TurnGuard};

/// One parsed provider output line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderEvent {
    /// An assistant text part; becomes one browser `delta`.
    Text(String),
    /// The provider reported an error event. Details are never forwarded.
    Error,
    /// A `step_finish` event (reason may be absent).
    StepFinish,
    /// Any other well-formed event (`step_start`, `tool_use`, future types):
    /// consumed silently. Session ids are extracted separately.
    Ignored,
    /// The line is not usable provider output (bad JSON, wrong shape).
    Malformed,
}

/// Parses one provider stdout line into a [`ProviderEvent`] plus the session
/// id it carries, if any.
///
/// Tolerated variants beyond the documented cheatsheet shape: a top-level
/// `{"type":"text_delta","delta":"..."}` line is treated as text. Everything
/// else unknown-but-well-formed is ignored; structurally wrong text/error
/// events are `Malformed`.
pub fn parse_provider_line(line: &str) -> (ProviderEvent, Option<String>) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return (ProviderEvent::Malformed, None);
    };
    let Some(obj) = value.as_object() else {
        return (ProviderEvent::Malformed, None);
    };
    let session = obj
        .get("sessionID")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let Some(kind) = obj.get("type").and_then(Value::as_str) else {
        return (ProviderEvent::Malformed, session);
    };
    match kind {
        "text" => {
            let text = obj
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(Value::as_str);
            match text {
                Some(text) => (ProviderEvent::Text(text.to_owned()), session),
                None => (ProviderEvent::Malformed, session),
            }
        }
        "text_delta" => match obj.get("delta").and_then(Value::as_str) {
            Some(delta) => (ProviderEvent::Text(delta.to_owned()), session),
            None => (ProviderEvent::Malformed, session),
        },
        "error" => (ProviderEvent::Error, session),
        "step_finish" => (ProviderEvent::StepFinish, session),
        _ => (ProviderEvent::Ignored, session),
    }
}

/// Builds the provider child command for one turn.
///
/// OpenCode mode is exactly, per the verified CLI surface
/// (`opencode run --help` and the CLI-commands docs):
/// `opencode run --standalone --format json --model opencode-go/muse-ember-1.1 --agent chat [--session <server-held id>]`
/// with the prompt on stdin and the per-conversation scratch directory as
/// cwd. Never `--continue` (that would continue the user's last session),
/// never `--auto`, `--fork`, `--worktree`, or `--file`.
/// The browser supplies none of these values.
pub fn build_command(
    provider: &ProviderKind,
    prior_session: Option<&str>,
    workdir: &Path,
) -> Command {
    let mut cmd = match provider {
        ProviderKind::Opencode { bin } => {
            let mut cmd = Command::new(bin);
            cmd.args([
                "run",
                "--standalone",
                "--format",
                "json",
                "--model",
                MODEL,
                "--agent",
                AGENT,
            ]);
            if let Some(session) = prior_session {
                cmd.args(["--session", session]);
            }
            cmd
        }
        ProviderKind::Fake { bin } => {
            let mut cmd = Command::new(bin);
            if let Some(session) = prior_session {
                cmd.args(["--session", session]);
            }
            cmd
        }
    };
    cmd.current_dir(workdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    cmd
}

/// Whether a parsed `debug agents` JSON document proves the seeded `chat`
/// agent is deny-all under OpenCode's last-matching-rule-wins semantics:
/// the agent exists, is primary, has a final `*`/`*` deny rule, and no
/// `allow`/`ask` rule follows that deny. Checked at startup; any doubt
/// fails closed and the server does not start.
pub fn deny_all_effective(agents_json: &str) -> bool {
    let Ok(Value::Array(agents)) = serde_json::from_str::<Value>(agents_json) else {
        return false;
    };
    let Some(chat) = agents
        .iter()
        .find(|a| a.get("id").and_then(Value::as_str) == Some(AGENT))
    else {
        return false;
    };
    if chat.get("mode").and_then(Value::as_str) != Some("primary") {
        return false;
    }
    let Some(rules) = chat.get("permissions").and_then(Value::as_array) else {
        return false;
    };
    let is_catchall_deny = |r: &Value| {
        r.get("action").and_then(Value::as_str) == Some("*")
            && r.get("resource").and_then(Value::as_str) == Some("*")
            && r.get("effect").and_then(Value::as_str) == Some("deny")
    };
    let Some(last_deny) = rules.iter().rposition(is_catchall_deny) else {
        return false;
    };
    rules[last_deny + 1..]
        .iter()
        .all(|r| r.get("effect").and_then(Value::as_str) == Some("deny"))
}

/// Builds one normalized browser SSE payload object. Field order in the
/// emitted JSON is not significant; clients must parse JSON, not match text.
///
/// Every payload carries the turn's server-generated `trace_id` when the
/// request has one. The id is baked into the stored payload strings at
/// send time, so a duplicate replay is byte-identical — including the
/// trace — and replays must keep building payloads through
/// `serde_json::Value` exactly like the original send, or key order (and
/// thus byte-identity) breaks.
fn event_payload(
    kind: &str,
    conversation_id: &str,
    turn_id: &str,
    seq: u64,
    trace_id: Option<&str>,
    extra: Value,
) -> (String, String) {
    let mut obj = json!({
        "conversation": conversation_id,
        "turn_id": turn_id,
        "seq": seq,
    })
    .as_object()
    .expect("object literal")
    .clone();
    obj.insert("kind".to_owned(), Value::String(kind.to_owned()));
    if let Some(trace_id) = trace_id {
        obj.insert("trace_id".to_owned(), Value::String(trace_id.to_owned()));
    }
    if let Value::Object(extra) = extra {
        obj.extend(extra);
    }
    (
        kind.to_owned(),
        serde_json::to_string(&Value::Object(obj)).expect("payload serializes"),
    )
}

/// Generic, secret-free message for an in-stream error code.
pub fn error_message(code: &str) -> &'static str {
    match code {
        "timeout" => "The request timed out.",
        "malformed_provider_output" => "The provider returned invalid output.",
        "output_too_large" => "The provider response was too large.",
        "provider_unavailable" => "The provider is unavailable.",
        _ => "The provider failed.",
    }
}

/// Kills a child and reaps it, bounded so a wedged process cannot hold the
/// turn open. `start_kill` sends SIGKILL on Unix; the bounded `wait` that
/// follows is the reap.
async fn terminate_and_reap(child: &mut Child) {
    let _ = child.start_kill();
    let _ = timeout(Duration::from_secs(5), child.wait()).await;
}

/// Drains a child's stderr to nowhere. Runs as its own task so a chatty
/// provider cannot deadlock on a full pipe. Content is never logged.
async fn drain_stderr(mut stderr: tokio::process::ChildStderr) {
    let mut buf = [0u8; 8192];
    loop {
        use tokio::io::AsyncReadExt;
        match stderr.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

/// The owned inputs of one admitted turn: everything the producer needs
/// that the handler already validated. Bundled so [`run_turn`] stays a
/// four-argument call; the browser supplies none of these values.
pub struct TurnRun {
    /// Browser-facing conversation id the events are addressed to.
    pub conversation_id: String,
    /// The admitted turn's client-chosen idempotency key.
    pub turn_id: String,
    /// Prompt text, verbatim as validated.
    pub prompt: String,
    /// Per-conversation scratch working directory for the child.
    pub workdir: std::path::PathBuf,
    /// This request's server-generated trace id, baked into every
    /// event payload (and therefore stable across replay).
    pub trace_id: Option<String>,
    /// Approved baggage for this turn's trace: the typed `ui.area` enum the
    /// handler's boundary parser accepted from the `baggage` header, or
    /// `None` when the header was absent or dropped wholesale. The raw
    /// header never reaches the producer.
    pub baggage: Option<crate::metrics::UiArea>,
}

/// Server-generated span identity and timing for one turn's local trace.
/// Minted by the producer (never supplied by the client): the root span
/// covers the whole turn, the child span starts at the provider spawn
/// attempt. `None` context (no span ids available) disables trace
/// recording for the turn; metrics and logging are unaffected.
struct TraceCtx {
    trace_id: String,
    root_span_id: String,
    child_span_id: String,
    root_start_ms: i64,
    child_start_ms: i64,
}

/// Mints one span id (16 lowercase hex, non-zero).
fn new_span_id() -> Option<String> {
    for _ in 0..3 {
        let id = crate::security::random_hex(8)?;
        if id.bytes().any(|b| b != b'0') {
            return Some(id);
        }
    }
    None
}

/// Records the completed trace for a terminal outcome. Called exactly
/// once per fresh turn from each terminal path (fail macro, cancelled,
/// ok, clean-exit-no-output, non-zero exit); replayed duplicates never
/// reach the producer, so they record no spans.
fn finish_trace(
    state: &ServiceState,
    ctx: &Option<TraceCtx>,
    baggage: Option<crate::metrics::UiArea>,
    outcome: &'static str,
) {
    let Some(ctx) = ctx else {
        return;
    };
    state.record_chat_turn_trace(crate::metrics::CompletedTrace {
        trace_id: ctx.trace_id.clone(),
        root_span_id: ctx.root_span_id.clone(),
        child_span_id: ctx.child_span_id.clone(),
        baggage,
        outcome,
        root_start_ms: ctx.root_start_ms,
        child_start_ms: ctx.child_start_ms,
        end_at_ms: crate::metrics::now_ms(),
    });
}

/// Runs one admitted turn to completion, sending normalized SSE events
/// through `sse`. The [`TurnGuard`] is consumed here: every exit path marks
/// the turn (`complete`/`fail`) before dropping the guard, and the guard's
/// drop is the safety net when the client disconnects mid-await.
pub async fn run_turn(state: Arc<ServiceState>, guard: TurnGuard, run: TurnRun, sse: Sender) {
    let TurnRun {
        conversation_id,
        turn_id,
        prompt,
        workdir,
        trace_id,
        baggage,
    } = run;
    let config = state.config.clone();
    state.ensure_metrics_flush_task();
    let turn_started = Instant::now();
    // Local trace context for this fresh turn: server-minted span ids over
    // the request's server-generated trace id. An inbound traceparent is
    // never consulted anywhere in this path.
    let root_start_ms = crate::metrics::now_ms();
    let mut trace_ctx = match (&trace_id, new_span_id(), new_span_id()) {
        (Some(trace_id), Some(root_span_id), Some(child_span_id)) => Some(TraceCtx {
            trace_id: trace_id.clone(),
            root_span_id,
            child_span_id,
            root_start_ms,
            child_start_ms: root_start_ms,
        }),
        _ => None,
    };
    // Sanitized lifecycle event for the opt-in log tail: static message and
    // outcome code only — never the prompt, ids, or provider detail.
    state.emit_log(
        crate::observability::LogLevel::Info,
        "vaelstan_server::provider",
        "Chat turn started",
        Some("started"),
        trace_id.as_deref(),
    );
    let prior_session = {
        // Re-read through shared state: the handler already validated the
        // conversation; fetch its current provider session.
        state
            .conversation(&conversation_id)
            .and_then(|c| c.provider_session())
    };

    let mut seq: u64 = 0;
    let mut events: Vec<(String, String)> = Vec::new();
    let mut captured_session: Option<String> = prior_session.clone();
    let mut saw_text = false;
    let mut saw_finish = false;
    let mut output_bytes: usize = 0;

    macro_rules! send_event {
        ($kind:expr, $extra:expr) => {{
            seq += 1;
            let (name, data) = event_payload(
                $kind,
                &conversation_id,
                &turn_id,
                seq,
                trace_id.as_deref(),
                $extra,
            );
            let is_terminal = name == "done" || name == "error";
            if !is_terminal {
                events.push((name.clone(), data.clone()));
            }
            match sse
                .send(Event::new(
                    name,
                    Json(serde_json::from_str::<Value>(&data).unwrap_or(Value::Null)),
                ))
                .await
            {
                Ok(()) => true,
                Err(_) => false, // client gone
            }
        }};
    }

    macro_rules! fail_turn {
        ($child:expr, $code:literal) => {{
            state.record_chat_turn_terminal(
                $code,
                turn_started.elapsed().as_secs_f64() * 1_000.0,
            );
            finish_trace(&state, &trace_ctx, baggage, $code);
            state.emit_log(
                crate::observability::LogLevel::Warn,
                "vaelstan_server::provider",
                "Chat turn failed",
                Some($code),
                trace_id.as_deref(),
            );
            if let Some(child) = $child.as_mut() {
                terminate_and_reap(child).await;
            }
            guard.fail($code);
            let _ = send_event!(
                "error",
                json!({"code": $code, "message": error_message($code)})
            );
            return;
        }};
    }

    if let Some(ctx) = trace_ctx.as_mut() {
        ctx.child_start_ms = crate::metrics::now_ms().max(ctx.root_start_ms);
    }
    let mut child: Option<Child> =
        match build_command(&config.provider, prior_session.as_deref(), &workdir).spawn() {
            Ok(child) => Some(child),
            Err(_) => {
                fail_turn!(Option::<Child>::None, "provider_unavailable");
            }
        };
    let Some(spawned) = child.as_mut() else {
        return;
    };
    let Some(mut stdin) = spawned.stdin.take() else {
        fail_turn!(child, "provider_unavailable");
    };
    let Some(stdout) = spawned.stdout.take() else {
        fail_turn!(child, "provider_unavailable");
    };
    let Some(stderr) = spawned.stderr.take() else {
        fail_turn!(child, "provider_unavailable");
    };
    let stderr_task = tokio::spawn(drain_stderr(stderr));

    if stdin.write_all(prompt.as_bytes()).await.is_err() {
        drop(stdin);
        fail_turn!(child, "provider_unavailable");
    }
    drop(stdin);

    let mut reader = BufReader::new(stdout);
    let deadline = Instant::now() + config.turn_timeout;
    let conv_handle = state.conversation(&conversation_id);

    'read_loop: loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            fail_turn!(child, "timeout");
        }
        let mut line: Vec<u8> = Vec::new();
        let read = timeout(remaining, reader.read_until(b'\n', &mut line)).await;
        let n = match read {
            Ok(Ok(n)) => n,
            Ok(Err(_)) => {
                fail_turn!(child, "provider_unavailable");
            }
            Err(_) => {
                fail_turn!(child, "timeout");
            }
        };
        if n == 0 {
            break 'read_loop; // EOF
        }
        if line.len() > MAX_PROVIDER_LINE_BYTES {
            fail_turn!(child, "malformed_provider_output");
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        let Ok(text_line) = String::from_utf8(line) else {
            fail_turn!(child, "malformed_provider_output");
        };
        if text_line.trim().is_empty() {
            continue;
        }
        let (event, session) = parse_provider_line(&text_line);
        if let Some(session_id) = session {
            if !crate::security::is_valid_session_id(&session_id) {
                fail_turn!(child, "malformed_provider_output");
            }
            match &captured_session {
                None => {
                    captured_session = Some(session_id.clone());
                    if let Some(conv) = &conv_handle {
                        conv.store_provider_session(&session_id);
                    }
                }
                Some(existing) if *existing == session_id => {}
                Some(_) => {
                    fail_turn!(child, "malformed_provider_output");
                }
            }
        }
        match event {
            ProviderEvent::Text(text) => {
                saw_text = true;
                output_bytes += text.len();
                if output_bytes > MAX_OUTPUT_BYTES {
                    fail_turn!(child, "output_too_large");
                }
                if !send_event!("delta", json!({"text": text})) {
                    // Client disconnected: kill the provider, mark cancelled
                    // via the guard drop, and stop. No error event is sent.
                    state.record_chat_turn_terminal(
                        "cancelled",
                        turn_started.elapsed().as_secs_f64() * 1_000.0,
                    );
                    finish_trace(&state, &trace_ctx, baggage, "cancelled");
                    state.emit_log(
                        crate::observability::LogLevel::Warn,
                        "vaelstan_server::provider",
                        "Chat turn cancelled",
                        Some("cancelled"),
                        trace_id.as_deref(),
                    );
                    if let Some(c) = child.as_mut() {
                        let _ = c.start_kill();
                    }
                    guard.fail("cancelled");
                    stderr_task.abort();
                    return;
                }
            }
            ProviderEvent::Error => {
                fail_turn!(child, "provider_error");
            }
            ProviderEvent::StepFinish => {
                saw_finish = true;
            }
            ProviderEvent::Ignored => {}
            ProviderEvent::Malformed => {
                fail_turn!(child, "malformed_provider_output");
            }
        }
    }

    // EOF: reap and judge by exit status plus what was actually seen.
    let status = match child.as_mut() {
        Some(c) => timeout(Duration::from_secs(5), c.wait())
            .await
            .ok()
            .and_then(|r| r.ok()),
        None => None,
    };
    stderr_task.abort();
    match status {
        Some(s) if s.success() && (saw_text || saw_finish) => {
            state.record_chat_turn_terminal("ok", turn_started.elapsed().as_secs_f64() * 1_000.0);
            finish_trace(&state, &trace_ctx, baggage, "ok");
            state.emit_log(
                crate::observability::LogLevel::Info,
                "vaelstan_server::provider",
                "Chat turn finished",
                Some("ok"),
                trace_id.as_deref(),
            );
            seq += 1;
            let (_name, data) = event_payload(
                "done",
                &conversation_id,
                &turn_id,
                seq,
                trace_id.as_deref(),
                json!({}),
            );
            events.push(("done".to_owned(), data.clone()));
            guard.complete(events);
            let _ = sse
                .send(Event::new(
                    "done",
                    Json(serde_json::from_str::<Value>(&data).unwrap_or(Value::Null)),
                ))
                .await;
        }
        Some(s) if s.success() => {
            state.record_chat_turn_terminal(
                "malformed_provider_output",
                turn_started.elapsed().as_secs_f64() * 1_000.0,
            );
            finish_trace(&state, &trace_ctx, baggage, "malformed_provider_output");
            state.emit_log(
                crate::observability::LogLevel::Warn,
                "vaelstan_server::provider",
                "Chat turn failed",
                Some("malformed_provider_output"),
                trace_id.as_deref(),
            );
            guard.fail("malformed_provider_output");
            let _ = send_event!(
                "error",
                json!({"code": "malformed_provider_output", "message": error_message("malformed_provider_output")})
            );
        }
        _ => {
            state.record_chat_turn_terminal(
                "provider_error",
                turn_started.elapsed().as_secs_f64() * 1_000.0,
            );
            finish_trace(&state, &trace_ctx, baggage, "provider_error");
            state.emit_log(
                crate::observability::LogLevel::Error,
                "vaelstan_server::provider",
                "Chat turn failed",
                Some("provider_error"),
                trace_id.as_deref(),
            );
            guard.fail("provider_error");
            let _ = send_event!(
                "error",
                json!({"code": "provider_error", "message": error_message("provider_error")})
            );
        }
    }
}

#[cfg(test)]
mod tests {
    // Unit tests, permitted case (§ Testing: integration first): exact
    // assertions on the NDJSON parser and the deny-all merge check —
    // pure functions whose branches are only verbosely reachable through
    // a full turn. Streaming behaviour is covered in `tests/chat_http.rs`.

    use super::*;

    #[test]
    fn parses_text_and_captures_session() {
        let line = r#"{"type":"text","sessionID":"ses_abc123","part":{"id":"prt_1","type":"text","text":"Hello, world"}}"#;
        let (event, session) = parse_provider_line(line);
        assert_eq!(event, ProviderEvent::Text("Hello, world".to_owned()));
        assert_eq!(session.as_deref(), Some("ses_abc123"));
    }

    #[test]
    fn parses_step_and_error_events() {
        let (event, _) = parse_provider_line(
            r#"{"type":"step_start","sessionID":"ses_x","part":{"type":"step-start"}}"#,
        );
        assert_eq!(event, ProviderEvent::Ignored);
        let (event, _) = parse_provider_line(
            r#"{"type":"step_finish","part":{"type":"step-finish","reason":"stop"}}"#,
        );
        assert_eq!(event, ProviderEvent::StepFinish);
        let (event, _) = parse_provider_line(
            r#"{"type":"error","error":{"name":"APIError","data":{"message":"boom"}}}"#,
        );
        assert_eq!(event, ProviderEvent::Error);
        let (event, _) = parse_provider_line(
            r#"{"type":"tool_use","part":{"type":"tool","tool":"bash","state":{"status":"completed"}}}"#,
        );
        assert_eq!(event, ProviderEvent::Ignored);
    }

    #[test]
    fn malformed_lines_are_malformed() {
        for line in [
            "not json",
            "[1,2,3]",
            r#"{"no_type":true}"#,
            r#"{"type":"text","part":{"type":"text"}}"#,
            r#"{"type":42}"#,
        ] {
            assert_eq!(
                parse_provider_line(line).0,
                ProviderEvent::Malformed,
                "line: {line}"
            );
        }
    }

    #[test]
    fn text_delta_variant_is_tolerated() {
        let (event, _) = parse_provider_line(r#"{"type":"text_delta","delta":"chunk"}"#);
        assert_eq!(event, ProviderEvent::Text("chunk".to_owned()));
    }

    #[test]
    fn deny_all_check() {
        let good = r#"[{"id":"chat","mode":"primary","permissions":[
            {"action":"*","resource":"*","effect":"allow"},
            {"action":"*","resource":"*","effect":"deny"},
            {"action":"browser","resource":"*","effect":"deny"}
        ]}]"#;
        assert!(deny_all_effective(good));
        let overridden = r#"[{"id":"chat","mode":"primary","permissions":[
            {"action":"*","resource":"*","effect":"deny"},
            {"action":"read","resource":"src/**","effect":"allow"}
        ]}]"#;
        assert!(!deny_all_effective(overridden));
        let no_agent = r#"[{"id":"build","mode":"primary","permissions":[]}]"#;
        assert!(!deny_all_effective(no_agent));
        let subagent_only = r#"[{"id":"chat","mode":"subagent","permissions":[
            {"action":"*","resource":"*","effect":"deny"}
        ]}]"#;
        assert!(!deny_all_effective(subagent_only));
        assert!(!deny_all_effective("not json"));
    }
}
