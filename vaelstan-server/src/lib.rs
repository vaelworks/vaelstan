//! Loopback-only local coding chat sample backend.
//!
//! Serves the built web UI (`ui/build`) and `POST /api/chat/turns` on
//! `127.0.0.1` only, streaming each turn as normalized Server-Sent Events
//! (`delta` / `done` / `error`). The server — never the browser — owns the
//! provider session mapping, the pinned model/agent, and the scratch
//! working directory. See this crate's README for the exact client
//! contract, configuration, and security caveats.
//!
//! Optionally (operator env only) streams bounded, sanitized,
//! server-generated application log events over SSE under
//! `/api/observability/*` — see [`crate::observability`] — and, behind a
//! second operator gate with an explicit database path, persists bounded
//! application metrics to a local SQLite sample store served at
//! `/api/observability/metrics` — see [`crate::metrics`]. The same store
//! (migration v2) also persists one local trace per fresh turn and one
//! correlated error row per failed turn, served session-guarded at
//! `/api/observability/traces` and `/api/observability/errors`: still
//! local sample data under server-generated trace ids, not a native
//! OpenTelemetry SDK/OTLP pipeline.
//!
//! Built directly on the published `laravel-rust` 0.4.0 with default
//! features disabled. No SQLx and no sibling Vaelx adapters anywhere; the
//! only database is the opt-in metrics store, on the published
//! `neotales-dbapi`/`neotales-migration` 0.1.x foundation crates.

pub mod api;
pub mod config;
pub mod handlers;
pub mod metrics;
pub mod observability;
pub mod provider;
pub mod security;
pub mod state;
pub mod validation;

use std::sync::Arc;

use laravel::Application;
use laravel::config::Env;
use laravel::crypt::{Cipher, Encrypter};
use laravel::http::middleware::{ConvertEmptyStringsToNull, SpoofMethods, TrimStrings};
use laravel::routing::Router;

use crate::config::ChatConfig;
use crate::state::ServiceState;

/// Builds the Laravel application for the given configuration and shared
/// state. Used by tests to drive the router in-process with the fake
/// provider. Panics on a startup failure (like any `create()`); `main`
/// uses [`build_app_builder`] instead.
pub fn build_app(config: ChatConfig, state: Arc<ServiceState>) -> Application {
    build_app_builder(config, state).create()
}

/// Builder form for `main`, which must report a startup failure via the
/// returned exit code rather than panicking the way `create()` does.
pub fn build_app_builder(
    config: ChatConfig,
    state: Arc<ServiceState>,
) -> laravel::foundation::ApplicationBuilder {
    let port = config.port;
    Application::configure()
        .with_errors(|errors, _config| {
            // Rewrite framework-rendered 400/413s for `/api/*` requests
            // (TrustHosts host rejection, the default 2 MiB body limit)
            // into the shared JSON envelope, so pre-stream API clients
            // only ever parse one error shape. Everything else keeps
            // Laravel's default rendering (documented exceptions).
            errors.respond(|response, _error, request| {
                crate::api::rewrite_framework_api_error(response, request)
            });
        })
        .replace_env(Env::from_process())
        .with_config(move |config, _env| {
            config.server.host = "127.0.0.1".to_owned();
            config.server.port = port;
            config.server.max_connections = 64;
            config.app.debug = false;
            if config.app.key.is_none() {
                config.app.key = Some(Encrypter::generate_key(Cipher::Aes256Cbc));
            }
        })
        .with_middleware(|middleware, _config| {
            // This server never uses Laravel's input tree: handlers take
            // the raw Axum request, so bodies are read exactly once, by
            // the handler, under its own limits and error contract. (The
            // Laravel `Request` extractor eagerly loads and validates
            // input, which is why handlers avoid it.) The input-transform
            // middleware is removed so no framework layer transforms or
            // pre-validates request data, and method spoofing
            // (`_method` fields / override headers) is removed because
            // this API has exactly one verb per route — a POST is a POST.
            middleware.remove::<TrimStrings>();
            middleware.remove::<ConvertEmptyStringsToNull>();
            middleware.remove::<SpoofMethods>();
            // Trust only loopback host names at the framework layer. The
            // handlers additionally require the exact loopback authority
            // including the bound port, so a trusted name on the wrong
            // port is still refused (403) by the application itself.
            middleware.trust_hosts(["127.0.0.1", "localhost", "::1"]);
        })
        .with_routing(move |routing, _config| {
            let state = Arc::clone(&state);
            routing.routes(move |route: &mut Router| {
                handlers::register_routes(route, state);
            });
        })
}
