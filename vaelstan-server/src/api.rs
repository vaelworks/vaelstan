//! The shared pre-stream error envelope and trace correlation.
//!
//! Every rejection before streaming starts — from this crate's handlers
//! or, for `/api/*` paths, rewritten from framework errors (see
//! [`rewrite_framework_api_error`]) — is the same JSON shape:
//!
//! ```json
//! {"error":{"code":"invalid_request","message":"Invalid request.","trace_id":"<32 lowercase hex>","fields":{"text":["must not be empty"]}}}
//! ```
//!
//! `code` is stable and greppable; callers match on it (and the HTTP
//! status), never on `message`, which is generic and never echos
//! request data, provider output, or filesystem paths. `fields` appears
//! only on `400 invalid_request` validation failures (see
//! [`crate::validation`]) and is omitted entirely otherwise, so
//! non-validation error bodies keep their original shape. `trace_id` is
//! generated per request by the server
//! ([`crate::security::new_trace_id`]) and mirrored in the
//! [`TRACE_ID_HEADER`](crate::config::TRACE_ID_HEADER) response header;
//! for a streamed turn the same id is stored in every SSE payload, so a
//! byte-identical replay carries the original trace in both payloads
//! and header.
//!
//! The non-uniform exceptions are deliberate and documented in the
//! crate README: non-`/api/*` framework errors keep Laravel's default
//! rendering, and static UI misses are plain-text `404`s for browsers.

use laravel::axum::body::Body;
use laravel::axum::http::Response as HttpResponse;
use laravel::http::{IntoResponse, Json, Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::config::TRACE_ID_HEADER;
use crate::validation::{FieldErrors, InvalidRequest};

/// Generates the trace id for one request (delegates to
/// [`crate::security::new_trace_id`]). `None` only when the OS random
/// source is unreadable; error bodies then omit `trace_id`.
pub fn new_trace_id() -> Option<String> {
    crate::security::new_trace_id()
}

/// Builds the `{"error":{...}}` body. `trace_id` and `fields` are
/// omitted when absent (a `None` trace, or a non-validation error), which
/// keeps pre-trace and non-validation bodies byte-compatible.
fn error_body(
    code: &str,
    message: &str,
    trace_id: Option<&str>,
    fields: Option<&FieldErrors>,
) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(trace_id) = trace_id {
        error["trace_id"] = json!(trace_id);
    }
    if let Some(fields) = fields
        && !fields.is_empty()
    {
        error["fields"] = fields.to_json();
    }
    json!({"error": error})
}

fn error_response(
    trace_id: Option<&str>,
    status: StatusCode,
    code: &str,
    message: &str,
    fields: Option<&FieldErrors>,
    retry_after_secs: Option<u64>,
) -> HttpResponse<Body> {
    let mut response = Json(error_body(code, message, trace_id, fields)).with_status(status);
    if let Some(trace_id) = trace_id {
        response = response.with_header(TRACE_ID_HEADER, trace_id.to_owned());
    }
    if let Some(secs) = retry_after_secs {
        response = response.with_header("retry-after", secs.to_string());
    }
    response.into_http()
}

/// Builds a pre-stream JSON error response: `status` plus the shared
/// envelope carrying `code`, the generic `message`, and `trace_id`
/// (mirrored in the `x-trace-id` header) when the request has one.
pub fn json_error(
    trace_id: Option<&str>,
    status: StatusCode,
    code: &str,
    message: &str,
) -> HttpResponse<Body> {
    error_response(trace_id, status, code, message, None, None)
}

/// Like [`json_error`], plus a `Retry-After: <secs>` header. Used for
/// capacity refusals, which never consume the `turn_id` and never create
/// a conversation, so a retry after the delay with the same `turn_id`
/// is safe (see the crate README's deduplication rules).
pub fn json_error_with_retry_after(
    trace_id: Option<&str>,
    status: StatusCode,
    code: &str,
    message: &str,
    retry_after_secs: u64,
) -> HttpResponse<Body> {
    error_response(
        trace_id,
        status,
        code,
        message,
        None,
        Some(retry_after_secs),
    )
}

/// Builds the `400 invalid_request` response for a failed
/// [`crate::validation::validate_turn_request`]: code and message are the
/// long-standing stable pair; `fields` is included additively when the
/// failure carries field errors (malformed JSON / trailing data carry
/// none). Validation on this endpoint stays `400`, not the framework's
/// `422`, so the shipped client contract is unchanged.
pub fn invalid_request_response(
    trace_id: Option<&str>,
    error: &InvalidRequest,
) -> HttpResponse<Body> {
    error_response(
        trace_id,
        StatusCode::BAD_REQUEST,
        "invalid_request",
        "Invalid request.",
        error.fields(),
        None,
    )
}

/// Rewrites a framework-rendered error response for an `/api/*` request
/// into the shared envelope. Registered as an `Errors::respond` hook in
/// [`crate::build_app_builder`]: Laravel's `TrustHosts` `400` (a
/// non-loopback host name, rejected before any handler runs) and its
/// default `413` body limit land here with the framework's own HTML /
/// `{"message":…}` rendering, which is exactly the non-uniformity pre-
/// stream clients cannot parse. Only `400` and `413` are rewritten
/// (`invalid_request` / `payload_too_large`, statuses preserved, fresh
/// trace generated); every other status and every non-`/api/*` path
/// keeps the framework rendering untouched — those are the documented
/// exceptions (see the crate README). The original error's context is
/// never copied into the body, so nothing about the request (host,
/// paths, sizes) leaks.
pub fn rewrite_framework_api_error(response: Response, request: &Request) -> Response {
    let path = request.path();
    if path != "/api" && !path.starts_with("/api/") {
        return response;
    }
    let (code, message) = match response.status() {
        StatusCode::BAD_REQUEST => ("invalid_request", "Invalid request."),
        StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "Request body is too large."),
        _ => return response,
    };
    let trace_id = new_trace_id();
    let mut rewritten =
        response.with_body(Json(error_body(code, message, trace_id.as_deref(), None)));
    if let Some(trace_id) = &trace_id {
        rewritten = rewritten.with_header(TRACE_ID_HEADER, trace_id.clone());
    }
    rewritten
}
