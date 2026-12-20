//! HTTP handlers: the chat turn endpoint, static UI serving, and fallbacks.
//!
//! Every rejection before streaming starts is a JSON body of the shape
//! `{"error":{"code":"<stable code>","message":"<generic message>","trace_id":"<32 hex>"}}`
//! with a matching status (see [`crate::api`]); validation failures add a
//! bounded `fields` map, capacity refusals add `Retry-After`. Messages never
//! echo request data, provider output, or filesystem paths. The deliberate
//! exceptions — framework rendering for non-`/api/*` paths and plain-text
//! static 404s — are documented in the crate README.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use laravel::axum::body::Body;
use laravel::axum::body::to_bytes;
use laravel::axum::extract::Request as AxumRequest;
use laravel::axum::http::{HeaderMap, Response as HttpResponse};
use laravel::cookie::{Cookie, SameSite};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, Response, StatusCode};
use laravel::routing::Router;
use serde_json::Value;

use crate::api;
use crate::config::{
    AGENT_FILE, BINDING_COOKIE, CONVERSATION_HEADER, MAX_BODY_BYTES, MAX_CONCURRENT_TURNS,
    MAX_CONVERSATIONS, RETRY_AFTER_SECS, TRACE_ID_HEADER,
};
use crate::provider;
use crate::security;
use crate::state::{AdmitError, AdmitOutcome, Conversation, ServiceState};
use crate::validation::validate_turn_request;

/// Builds the `429 too_many_active_turns` refusal shared by the
/// capacity pre-check and the admission refusal below.
fn too_many_active_turns(trace_id: Option<&str>) -> HttpResponse<Body> {
    api::json_error_with_retry_after(
        trace_id,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_active_turns",
        "Too many active turns. Try again later with the same turn_id.",
        RETRY_AFTER_SECS,
    )
}

/// Reads a header as an owned string (non-UTF8/visible-ASCII values read as
/// absent, matching the framework's `Request::header`).
pub(crate) fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned)
}

/// Reads one cookie value from the raw `Cookie` header.
pub(crate) fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = header_str(headers, "cookie")?;
    raw.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.trim().to_owned())
}

/// Whether the request declares a JSON content type (parameters allowed).
pub(crate) fn json_content_type_ok(headers: &HeaderMap) -> bool {
    header_str(headers, "content-type").is_some_and(|ct| {
        let ct = ct.trim().to_ascii_lowercase();
        ct == "application/json" || ct.starts_with("application/json;")
    })
}

/// Registers every route. The chat endpoint is a POST under the fixed
/// `/api/chat/turns` path; the catch-all GET serves the built UI; the
/// fallback answers unknown API paths with JSON 404 and everything else
/// with the static handler (which itself decides SPA fallback vs 404).
pub fn register_routes(route: &mut Router, state: Arc<ServiceState>) {
    let chat_state = Arc::clone(&state);
    // No LimitBody middleware here on purpose: the handler enforces the
    // stricter MAX_BODY_BYTES cap itself (declared length pre-check plus
    // bounded read). Bodies over the framework's own 2 MiB default are
    // rejected by Laravel's routing layer before the handler runs; the
    // `Errors::respond` hook in `lib.rs` rewrites those `/api/*` 413s
    // (and TrustHosts 400s) into the shared JSON envelope.
    route.post("/api/chat/turns", move |request: AxumRequest| {
        let state = Arc::clone(&chat_state);
        async move { chat_turn(state, request).await }
    });

    // Observability routes (stage 1): registered before the catch-all so
    // the SPA fallback can never swallow them. Disabled servers answer
    // every one with the standardized 503 (see `crate::observability`).
    let obs_state = Arc::clone(&state);
    route.post("/api/observability/session", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::observability::session_handler(state, request).await }
    });
    let obs_state = Arc::clone(&state);
    route.get("/api/observability/status", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::observability::status_handler(state, request).await }
    });
    let obs_state = Arc::clone(&state);
    route.get(
        "/api/observability/logs/stream",
        move |request: AxumRequest| {
            let state = Arc::clone(&obs_state);
            async move { crate::observability::stream_handler(state, request).await }
        },
    );
    let obs_state = Arc::clone(&state);
    route.post("/api/observability/level", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::observability::level_handler(state, request).await }
    });
    let obs_state = Arc::clone(&state);
    route.get("/api/observability/metrics", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::metrics::metrics_handler(state, request).await }
    });
    let obs_state = Arc::clone(&state);
    route.get("/api/observability/traces", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::metrics::traces_handler(state, request).await }
    });
    let obs_state = Arc::clone(&state);
    route.get(
        "/api/observability/traces/{trace_id}",
        move |request: AxumRequest| {
            let state = Arc::clone(&obs_state);
            async move { crate::metrics::trace_detail_handler(state, request).await }
        },
    );
    let obs_state = Arc::clone(&state);
    route.get("/api/observability/errors", move |request: AxumRequest| {
        let state = Arc::clone(&obs_state);
        async move { crate::metrics::errors_handler(state, request).await }
    });

    let static_state = Arc::clone(&state);
    route.get("/", move |request: AxumRequest| {
        let state = Arc::clone(&static_state);
        async move { serve_static(state, request, "").await }
    });
    let static_state = Arc::clone(&state);
    route.get("/{*path}", move |request: AxumRequest| {
        let state = Arc::clone(&static_state);
        async move {
            let path = request.uri().path().to_owned();
            serve_static(state, request, &path).await
        }
    });

    route.fallback(|request: AxumRequest| async move {
        let trace_id = api::new_trace_id();
        let trace = trace_id.as_deref();
        let path = request.uri().path().to_owned();
        if path == "/api" || path.starts_with("/api/") {
            api::json_error(trace, StatusCode::NOT_FOUND, "not_found", "Not found.")
        } else {
            // Non-GET methods on UI paths have no meaning here.
            api::json_error(
                trace,
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
            )
        }
    });
}

/// Handles one chat turn. See the crate README for the full contract.
async fn chat_turn(state: Arc<ServiceState>, request: AxumRequest) -> HttpResponse<Body> {
    let port = state.config.port;
    // One server-generated trace id for this whole request: it lands in
    // every pre-stream error body/header below, and (for a fresh turn)
    // in every SSE payload, where the stored payloads keep it stable
    // across byte-identical replays.
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();

    let headers = request.headers().clone();
    // Host must name this loopback authority exactly.
    if !security::host_allowed(header_str(&headers, "host").as_deref(), port) {
        return api::json_error(
            trace,
            StatusCode::FORBIDDEN,
            "forbidden_origin",
            "Request origin is not allowed.",
        );
    }
    // Mutations must carry an Origin (browsers always send one on POST
    // fetch) and it must be exactly this loopback origin.
    if !security::origin_allowed(header_str(&headers, "origin").as_deref(), port) {
        return api::json_error(
            trace,
            StatusCode::FORBIDDEN,
            "forbidden_origin",
            "Request origin is not allowed.",
        );
    }
    if !json_content_type_ok(&headers) {
        return api::json_error(
            trace,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "Expected application/json.",
        );
    }
    if let Some(len) =
        header_str(&headers, "content-length").and_then(|v| v.trim().parse::<usize>().ok())
        && len > MAX_BODY_BYTES
    {
        return api::json_error(
            trace,
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "Request body is too large.",
        );
    }
    let cookie_token = cookie_value(&headers, BINDING_COOKIE);
    // Approved baggage for this turn's local trace: the boundary parser
    // keeps only the typed `ui.area` enum member and drops the whole header
    // on anything else — the raw header is never stored or forwarded. (An
    // inbound `traceparent`/`x-trace-id` is likewise never consulted: the
    // trace id above is always server-generated.)
    let baggage = crate::metrics::parse_baggage_header(header_str(&headers, "baggage").as_deref());

    // Read the raw body ourselves so the schema is exact (unknown fields
    // rejected) and framework input transforms cannot alter the prompt.
    let body = match to_bytes(request.into_body(), MAX_BODY_BYTES).await {
        Ok(body) => body,
        Err(_) => {
            return api::json_error(
                trace,
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "Request body is too large.",
            );
        }
    };
    // Typed validation (unknown/duplicate/wrong-typed/invalid fields are
    // reported per field) happens before any existence or binding check:
    // a well-formed body is not proof the caller may use the conversation.
    let parsed = match validate_turn_request(&body) {
        Ok(parsed) => parsed,
        Err(error) => return api::invalid_request_response(trace, &error),
    };

    // Resolve or create the conversation. The browser never supplies a
    // provider session, model, or working directory — only this opaque id.
    // (`parsed.conversation` shape was validated above; `None` covers both
    // an omitted field and an explicit JSON null.)
    let (conversation, is_new) = match &parsed.conversation {
        Some(id) => {
            let Some(conv) = state.conversation(id) else {
                return api::json_error(
                    trace,
                    StatusCode::NOT_FOUND,
                    "conversation_not_found",
                    "Conversation not found.",
                );
            };
            if !conv.binding_matches(cookie_token.as_deref()) {
                return api::json_error(
                    trace,
                    StatusCode::FORBIDDEN,
                    "conversation_forbidden",
                    "Conversation is bound to another browser.",
                );
            }
            (conv, false)
        }
        None => {
            // Global-capacity pre-check, before creating anything: a
            // refusal here must not leak a conversation slot (or its
            // scratch directory) the client was never told about. The
            // admission refusal below cleans up the race where a slot is
            // taken between this check and admission.
            if state.active_turn_count() >= MAX_CONCURRENT_TURNS {
                return too_many_active_turns(trace);
            }
            match create_conversation(&state, trace) {
                Ok(conv) => (conv, true),
                Err(response) => return response,
            }
        }
    };

    match state.admit_turn(&conversation, &parsed.turn_id, &parsed.text) {
        AdmitOutcome::Replay(events) => {
            state.record_chat_turn_replayed();
            state.emit_log(
                crate::observability::LogLevel::Debug,
                "vaelstan_server::provider",
                "Chat turn replayed",
                Some("replayed"),
                trace,
            );
            replay_response(&conversation.id, events, trace_id)
        }
        AdmitOutcome::TurnIdReused => api::json_error(
            trace,
            StatusCode::CONFLICT,
            "turn_id_reused",
            "This turn_id was already used with different text.",
        ),
        AdmitOutcome::TurnFailed => api::json_error(
            trace,
            StatusCode::CONFLICT,
            "turn_failed",
            "This turn_id already failed. Use a new turn_id to retry.",
        ),
        AdmitOutcome::Refused(AdmitError::ConversationBusy) => api::json_error(
            trace,
            StatusCode::CONFLICT,
            "conversation_busy",
            "A turn is already in progress for this conversation.",
        ),
        AdmitOutcome::Refused(AdmitError::TooManyActiveTurns) => {
            if is_new {
                discard_new_conversation(&state, &conversation);
            }
            too_many_active_turns(trace)
        }
        AdmitOutcome::Fresh(guard) => {
            state.record_chat_turn_admitted();
            let trace_for_header = trace_id.clone();
            let conversation_id = conversation.id.clone();
            let turn_id = parsed.turn_id.clone();
            let prompt = parsed.text.clone();
            let workdir = conversation.workdir.clone();
            let producer_state = Arc::clone(&state);
            let mut stream = EventStream::channel(async move |sse| {
                provider::run_turn(
                    producer_state,
                    guard,
                    provider::TurnRun {
                        conversation_id,
                        turn_id,
                        prompt,
                        workdir,
                        trace_id,
                        baggage,
                    },
                    sse,
                )
                .await;
                Ok(())
            })
            .without_end_event();
            stream = stream.with_header(CONVERSATION_HEADER, conversation.id.clone());
            if let Some(trace_id) = &trace_for_header {
                stream = stream.with_header(TRACE_ID_HEADER, trace_id.clone());
            }
            if is_new {
                stream =
                    stream.with_cookie(binding_cookie(conversation.binding_token().to_owned()));
            }
            Response::new(stream).into_http()
        }
    }
}

/// Undoes a just-created conversation whose first turn was refused for
/// global capacity: removes the registry entry (freeing the slot) and
/// its scratch directory, so the `429` leaves nothing behind that the
/// client was never told about.
fn discard_new_conversation(state: &Arc<ServiceState>, conversation: &Arc<Conversation>) {
    if state.remove_conversation(&conversation.id) {
        let _ = std::fs::remove_dir_all(&conversation.workdir);
    }
}

fn binding_cookie(token: String) -> Cookie {
    Cookie::new(BINDING_COOKIE, token)
        .path("/api/chat")
        .http_only(true)
        .same_site(SameSite::Strict)
        .max_age(std::time::Duration::from_secs(3_600))
}

/// Builds the `503 conversation_limit` refusal. No conversation (and no
/// scratch directory) is left behind by this path, so the client simply
/// retries later, still omitting `conversation`.
fn conversation_limit(trace_id: Option<&str>) -> HttpResponse<Body> {
    api::json_error_with_retry_after(
        trace_id,
        StatusCode::SERVICE_UNAVAILABLE,
        "conversation_limit",
        "Too many conversations. Try again later.",
        RETRY_AFTER_SECS,
    )
}

/// Creates a conversation record plus its scratch working directory seeded
/// with the deny-all agent definition. Fails closed (500, generic) when the
/// scratch tree cannot be prepared; the underlying I/O failure is reported
/// to the operator only as its [`std::io::ErrorKind`] plus the request
/// trace id — never the path, prompt, or error text.
fn create_conversation(
    state: &Arc<ServiceState>,
    trace_id: Option<&str>,
) -> Result<Arc<Conversation>, HttpResponse<Body>> {
    let unavailable = || {
        api::json_error(
            trace_id,
            StatusCode::INTERNAL_SERVER_ERROR,
            "provider_unavailable",
            "The provider is unavailable.",
        )
    };
    if state.sweep_and_count() >= MAX_CONVERSATIONS {
        return Err(conversation_limit(trace_id));
    }
    let id = security::new_conversation_id().ok_or_else(unavailable)?;
    let token = security::new_binding_token().ok_or_else(unavailable)?;
    let workdir = state.config.scratch_root.join(&id);
    let agent_dir = workdir.join(".opencode").join("agents");
    let prepare = std::fs::create_dir_all(&agent_dir)
        .and_then(|()| std::fs::write(agent_dir.join("chat.md"), AGENT_FILE));
    if let Err(error) = prepare {
        eprintln!(
            "vaelstan-server: scratch preparation failed ({:?}) trace_id={}",
            error.kind(),
            trace_id.unwrap_or("-")
        );
        return Err(unavailable());
    }
    match state.create_conversation(id, token, workdir.clone()) {
        Some(conv) => Ok(conv),
        None => {
            // Lost a race for the last conversation slot: do not orphan
            // the scratch directory just seeded.
            let _ = std::fs::remove_dir_all(&workdir);
            Err(conversation_limit(trace_id))
        }
    }
}

/// The `trace_id` stored in one serialized SSE payload, if present.
fn stored_trace_id(data: &str) -> Option<String> {
    let value: Value = serde_json::from_str(data).ok()?;
    value.get("trace_id")?.as_str().map(ToOwned::to_owned)
}

/// Streams a completed turn's stored events back, byte-identical payloads,
/// without touching the provider. The trace id stored in the original
/// payloads is reused for the `x-trace-id` header (falling back to this
/// request's trace only for payloads recorded before trace ids existed),
/// so payloads and header stay stable across the replay.
fn replay_response(
    conversation_id: &str,
    events: Vec<(String, String)>,
    request_trace_id: Option<String>,
) -> HttpResponse<Body> {
    let header_trace_id = events
        .first()
        .and_then(|(_, data)| stored_trace_id(data))
        .or(request_trace_id);
    let mut stream = EventStream::channel(async move |sse| {
        for (name, data) in &events {
            let value: Value = serde_json::from_str(data).unwrap_or(Value::Null);
            if sse
                .send(Event::new(name.clone(), Json(value)))
                .await
                .is_err()
            {
                break;
            }
        }
        Ok(())
    })
    .without_end_event()
    .with_header(CONVERSATION_HEADER, conversation_id.to_owned());
    if let Some(trace_id) = header_trace_id {
        stream = stream.with_header(TRACE_ID_HEADER, trace_id);
    }
    Response::new(stream).into_http()
}

/// Serves one file from the built UI tree, or the SPA fallback.
///
/// `raw_path` is the request path (percent-encoded). Traversal segments are
/// rejected; the canonical target must stay inside the canonical UI dir.
/// Extensionless unknown paths fall back to `index.html`; missing files
/// with an extension are a plain 404. Unknown `/api/*` paths are JSON 404.
async fn serve_static(
    state: Arc<ServiceState>,
    request: AxumRequest,
    raw_path: &str,
) -> HttpResponse<Body> {
    let port = state.config.port;
    let trace_id = api::new_trace_id();
    let trace = trace_id.as_deref();
    let headers = request.headers().clone();
    if !security::host_allowed(header_str(&headers, "host").as_deref(), port) {
        return api::json_error(
            trace,
            StatusCode::FORBIDDEN,
            "forbidden_origin",
            "Request origin is not allowed.",
        );
    }
    if let Some(origin) = header_str(&headers, "origin")
        && !security::origin_allowed(Some(origin.as_str()), port)
    {
        return api::json_error(
            trace,
            StatusCode::FORBIDDEN,
            "forbidden_origin",
            "Request origin is not allowed.",
        );
    }

    let Some(decoded) = security::percent_decode(if raw_path.is_empty() { "/" } else { raw_path })
    else {
        return plain_not_found();
    };
    if decoded == "/api" || decoded.starts_with("/api/") {
        return api::json_error(trace, StatusCode::NOT_FOUND, "not_found", "Not found.");
    }

    let ui_dir = state.config.ui_dir.clone();
    let relative = decoded.trim_start_matches('/');
    let segments: Vec<&str> = relative.split('/').filter(|s| !s.is_empty()).collect();
    if segments
        .iter()
        .any(|s| *s == ".." || *s == "." || s.contains('\\') || s.chars().any(|c| c.is_control()))
    {
        return plain_not_found();
    }

    let mut target = ui_dir.join("index.html");
    let mut is_index = relative.is_empty();
    if !segments.is_empty() {
        let candidate: PathBuf = segments.iter().collect();
        let joined = ui_dir.join(&candidate);
        if joined.is_file() {
            match (ui_dir.canonicalize(), joined.canonicalize()) {
                (Ok(root), Ok(real)) if real.starts_with(&root) => {
                    target = real;
                    is_index = candidate.file_name().is_some_and(|n| n == "index.html");
                }
                _ => return plain_not_found(),
            }
        } else if has_extension(&candidate) {
            return plain_not_found();
        }
        // Extensionless unknown paths keep the index fallback.
    }

    let bytes = match tokio::fs::read(&target).await {
        Ok(bytes) => bytes,
        Err(_) => return plain_not_found(),
    };
    let content_type = content_type_for(&target);
    let cache = if is_index {
        "no-cache"
    } else if relative.starts_with("_app/immutable/") {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };
    Response::new(bytes)
        .with_header("content-type", content_type)
        .with_header("cache-control", cache)
        .with_header("x-content-type-options", "nosniff")
        .into_http()
}

/// The static-miss 404: deliberately plain text for browsers (documented
/// exception to the JSON envelope — see the crate README). Carries no
/// trace id and never echoes the requested path.
fn plain_not_found() -> HttpResponse<Body> {
    Response::new("Not found.")
        .with_status(StatusCode::NOT_FOUND)
        .with_header("content-type", "text/plain; charset=utf-8")
        .into_http()
}

fn has_extension(path: &Path) -> bool {
    path.extension().is_some_and(|e| !e.is_empty())
}

/// Minimal content-type map for built web assets.
fn content_type_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}
