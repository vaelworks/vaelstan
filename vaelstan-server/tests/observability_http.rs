//! HTTP integration tests for opt-in local log streaming (`/api/observability/*`).
//!
//! Runs the real Laravel router in-process (own test binary, so enabling
//! observability state here cannot affect `chat_http.rs`). Finite JSON
//! routes go through the framework test client; the infinite SSE tail is
//! driven over a raw streaming response (`into_router().oneshot`) so
//! replay, resume, gaps, and the subscriber cap are observed on the wire,
//! with the offline fake provider for genuine turn events. No network, no
//! model, no live prompt.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use laravel::Application;
use laravel::stream::StreamExt;
use laravel::testing::{MakesHttpRequests, TestResponse};
use serde_json::{Value, json};
use tower::ServiceExt as _;
use vaelstan_server::build_app;
use vaelstan_server::config::{ChatConfig, ProviderKind};
use vaelstan_server::observability::{CaptureLevel, LogField, LogLevel, OBS_COOKIE};
use vaelstan_server::state::ServiceState;

const HOST: &str = "127.0.0.1:8000";
const ORIGIN: &str = "http://127.0.0.1:8000";

struct TestSetup {
    app: Application,
    state: Arc<ServiceState>,
    root: PathBuf,
}

impl Drop for TestSetup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn setup(obs_enabled: bool) -> TestSetup {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("vaelstan-obs-test-{}-{n}", std::process::id()));
    let ui_dir = root.join("ui");
    let scratch = root.join("scratch");
    fs::create_dir_all(&ui_dir).unwrap();
    fs::create_dir_all(&scratch).unwrap();
    fs::write(
        ui_dir.join("index.html"),
        "<!doctype html><title>ui</title>",
    )
    .unwrap();

    let fake_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake_provider.sh");
    let fake_bin = root.join("fake_provider.sh");
    fs::copy(&fake_src, &fake_bin).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fake_bin, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let config = ChatConfig {
        port: 8000,
        ui_dir,
        scratch_root: scratch,
        provider: ProviderKind::Fake { bin: fake_bin },
        turn_timeout: Duration::from_secs(10),
        conversation_ttl: Duration::from_secs(3_600),
        obs_enabled,
        obs_capture_level: CaptureLevel::Info,
        metrics: None,
    };
    let state = ServiceState::new(config.clone());
    let app = build_app(config, Arc::clone(&state));
    TestSetup { app, state, root }
}

fn obs(s: &TestSetup) -> &Arc<vaelstan_server::observability::ObservabilityState> {
    s.state.observability().expect("observability enabled")
}

fn parse_sse(text: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut name = String::new();
        let mut data = String::new();
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("event:") {
                name = rest.trim().to_owned();
            } else if let Some(rest) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(rest.trim());
            }
        }
        if !name.is_empty() && !data.is_empty() {
            out.push((
                name,
                serde_json::from_str(&data)
                    .unwrap_or_else(|e| panic!("SSE data not JSON: {e}: {block}")),
            ));
        }
    }
    out
}

/// Mints a session the way the page does and returns the cookie token.
async fn mint_session(app: &Application) -> (TestResponse, String) {
    let response = app
        .post("/api/observability/session")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({}))
        .await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "session mint: {:?}",
        response.json()
    );
    let token = response.cookie(OBS_COOKIE).expect("session cookie set");
    (response, token)
}

type DataStream = laravel::axum::body::BodyDataStream;

/// Opens the SSE tail over a raw streaming response.
async fn open_stream(app: &Application, token: &str, after: u64) -> (u16, DataStream) {
    let request = http::Request::get(format!(
        "http://127.0.0.1:8000/api/observability/logs/stream?after={after}"
    ))
    .header("host", HOST)
    .header("cookie", format!("{OBS_COOKIE}={token}"))
    .body(laravel::axum::body::Body::empty())
    .unwrap();
    let response = app.clone().into_router().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let stream = response.into_body().into_data_stream();
    (status, stream)
}

/// Reads chunks until `needle` appears in the accumulated SSE text.
async fn read_until(stream: &mut DataStream, needle: &str) -> String {
    let mut text = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !text.contains(needle) {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for {needle:?}; got:\n{text}"
        );
        match tokio::time::timeout(remaining, stream.next()).await {
            Ok(Some(Ok(chunk))) => text.push_str(&String::from_utf8_lossy(&chunk)),
            Ok(_) => break,
            Err(_) => panic!("timed out waiting for {needle:?}; got:\n{text}"),
        }
    }
    assert!(
        text.contains(needle),
        "expected {needle:?} in stream:\n{text}"
    );
    text
}

fn emit(s: &TestSetup, message: &str, outcome: &str) {
    obs(s).emit(
        LogLevel::Info,
        "vaelstan_server::provider",
        message,
        &[LogField::text("outcome", outcome)],
        None,
    );
}

#[tokio::test]
async fn disabled_server_answers_every_route_with_standardized_503() {
    let s = setup(false);
    assert!(s.state.observability().is_none());

    for response in [
        s.app
            .post("/api/observability/session")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .json(json!({}))
            .await,
        s.app
            .get("/api/observability/status")
            .header("host", HOST)
            .await,
        s.app
            .post("/api/observability/level")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .json(json!({"level": "debug"}))
            .await,
    ] {
        assert_eq!(response.status().as_u16(), 503);
        assert_eq!(response.json()["error"]["code"], "obs_disabled");
        let trace = response
            .header("x-trace-id")
            .expect("trace header")
            .to_owned();
        assert_eq!(trace.len(), 32);
        assert_eq!(
            response.json()["error"]["trace_id"].as_str(),
            Some(trace.as_str())
        );
    }

    // The stream route is a finite JSON refusal too, never an SPA page.
    let stream = s
        .app
        .get("/api/observability/logs/stream?after=0")
        .header("host", HOST)
        .await;
    assert_eq!(stream.status().as_u16(), 503);
    assert_eq!(stream.json()["error"]["code"], "obs_disabled");
}

#[tokio::test]
async fn session_mint_is_host_origin_guarded_and_status_needs_it() {
    let s = setup(true);

    // No session cookie yet: status refuses.
    let refused = s
        .app
        .get("/api/observability/status")
        .header("host", HOST)
        .await;
    assert_eq!(refused.status().as_u16(), 403);
    assert_eq!(refused.json()["error"]["code"], "observability_forbidden");

    // Wrong host / wrong origin cannot mint.
    let bad_host = s
        .app
        .post("/api/observability/session")
        .header("host", "127.0.0.1:9999")
        .header("origin", ORIGIN)
        .json(json!({}))
        .await;
    assert_eq!(bad_host.status().as_u16(), 403);
    assert_eq!(bad_host.json()["error"]["code"], "forbidden_origin");
    let bad_origin = s
        .app
        .post("/api/observability/session")
        .header("host", HOST)
        .header("origin", "http://evil.example:8000")
        .json(json!({}))
        .await;
    assert_eq!(bad_origin.status().as_u16(), 403);
    assert_eq!(bad_origin.json()["error"]["code"], "forbidden_origin");

    // No token field exists to send: strict empty body rejects any key.
    let with_token = s
        .app
        .post("/api/observability/session")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"token": "anything"}))
        .await;
    assert_eq!(with_token.status().as_u16(), 400);
    assert_eq!(
        with_token.json()["error"]["fields"]["token"],
        json!(["unknown field"])
    );

    let (session_response, _token) = mint_session(&s.app).await;
    let set_cookie = session_response
        .header("set-cookie")
        .expect("set-cookie header")
        .to_owned();
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Strict"), "{set_cookie}");
    assert!(
        set_cookie.contains("Path=/api/observability"),
        "{set_cookie}"
    );

    let status = s
        .app
        .get("/api/observability/status")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(status.status().as_u16(), 200, "{:?}", status.json());
    let body = status.json();
    assert_eq!(body["enabled"], true);
    assert_eq!(body["capture_level"], "info");
    assert_eq!(body["boot_id"].as_str().unwrap().len(), 32);
    assert!(
        body["ring"]["latest_seq"].as_u64().unwrap() >= 1,
        "boot demo record"
    );
    assert_eq!(body["limits"]["max_subscribers"], 4);
}

#[tokio::test]
async fn stream_replays_then_resumes_without_duplicates() {
    let s = setup(true);
    let (_session, token) = mint_session(&s.app).await;
    emit(&s, "Chat turn started", "started");
    emit(&s, "Chat turn finished", "ok");

    let (status, mut stream) = open_stream(&s.app, &token, 0).await;
    assert_eq!(status, 200);
    let text = read_until(&mut stream, "\"outcome\":\"ok\"").await;
    let events = parse_sse(&text);
    assert_eq!(events[0].0, "hello");
    assert_eq!(events[0].1["boot_id"].as_str().unwrap().len(), 32);
    assert_eq!(events[0].1["capture_level"], "info");
    let logs: Vec<&Value> = events
        .iter()
        .filter(|(name, _)| name == "log")
        .map(|(_, v)| v)
        .collect();
    // Boot demo + the two emitted records, in order, no gap for a fresh client.
    assert!(events.iter().all(|(name, _)| name != "gap"), "{events:?}");
    assert_eq!(logs[0]["message"], "Log streaming ready sample formatting");
    assert_eq!(logs[1]["fields"]["outcome"], "started");
    assert_eq!(logs[2]["fields"]["outcome"], "ok");
    let last_seq = logs.last().unwrap()["seq"].as_u64().unwrap();
    drop(stream);

    // Resume strictly after last_seq: hello only, then the next live record.
    let (status, mut stream) = open_stream(&s.app, &token, last_seq).await;
    assert_eq!(status, 200);
    let hello_text = read_until(&mut stream, "\"kind\":\"hello\"").await;
    let hello_events = parse_sse(&hello_text);
    assert!(
        hello_events.iter().all(|(name, _)| name == "hello"),
        "no replayed records past the resume point: {hello_events:?}"
    );
    emit(&s, "Chat turn started", "started");
    let live_text = read_until(&mut stream, "\"outcome\":\"started\"").await;
    let live = parse_sse(&live_text);
    let live_logs: Vec<&Value> = live
        .iter()
        .filter(|(name, _)| name == "log")
        .map(|(_, v)| v)
        .collect();
    assert_eq!(live_logs.len(), 1);
    assert_eq!(live_logs[0]["seq"].as_u64().unwrap(), last_seq + 1);
    drop(stream);
}

#[tokio::test]
async fn stream_signals_an_explicit_gap_when_resuming_behind_the_ring() {
    let s = setup(true);
    let (_session, token) = mint_session(&s.app).await;
    // Evict the early records: 600 more records past the 512-event cap.
    for _ in 0..600 {
        emit(&s, "Chat turn started", "started");
    }
    let (status, mut stream) = open_stream(&s.app, &token, 1).await;
    assert_eq!(status, 200);
    let text = read_until(&mut stream, "\"kind\":\"gap\"").await;
    let events = parse_sse(&text);
    let gap = events
        .iter()
        .find(|(name, _)| name == "gap")
        .map(|(_, v)| v)
        .expect("gap event present");
    assert_eq!(gap["reason"], "evicted");
    assert_eq!(gap["from"], 2);
    assert!(gap["to"].as_u64().unwrap() >= 2);
    // Replay continues at the oldest retained record, right after the gap.
    let text = read_until(&mut stream, "\"outcome\":\"started\"").await;
    let events = parse_sse(&text);
    let first_log = events.iter().find(|(name, _)| name == "log").unwrap();
    assert_eq!(
        first_log.1["seq"].as_u64().unwrap(),
        gap["to"].as_u64().unwrap() + 1
    );
    drop(stream);
}

#[tokio::test]
async fn fifth_live_subscriber_is_refused_with_retry_after() {
    let s = setup(true);
    let (session_response, _token) = mint_session(&s.app).await;

    let mut streams = Vec::new();
    for _ in 0..4 {
        let (status, mut stream) = open_stream(&s.app, &_token, 0).await;
        assert_eq!(status, 200);
        let _ = read_until(&mut stream, "\"kind\":\"hello\"").await;
        streams.push(stream);
    }
    assert_eq!(obs(&s).subscriber_count(), 4);

    let refused = s
        .app
        .get("/api/observability/logs/stream?after=0")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(refused.status().as_u16(), 429);
    assert_eq!(refused.json()["error"]["code"], "too_many_tail_subscribers");
    assert_eq!(refused.header("retry-after"), Some("1"));

    drop(streams);
    tokio::time::timeout(Duration::from_secs(10), async {
        while obs(&s).subscriber_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("subscriber slots release on disconnect");
}

#[tokio::test]
async fn level_change_needs_session_is_validated_and_shows_in_band() {
    let s = setup(true);
    let (session_response, token) = mint_session(&s.app).await;

    // Without a session: forbidden (valid body, so validation passes first).
    let unauthenticated = s
        .app
        .post("/api/observability/level")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"level": "debug"}))
        .await;
    assert_eq!(unauthenticated.status().as_u16(), 403);
    assert_eq!(
        unauthenticated.json()["error"]["code"],
        "observability_forbidden"
    );

    // Invalid level names are field errors, values never echoed.
    let invalid = s
        .app
        .post("/api/observability/level")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .cookie(OBS_COOKIE, &token)
        .json(json!({"level": "chatty"}))
        .await;
    assert_eq!(invalid.status().as_u16(), 400);
    assert_eq!(
        invalid.json()["error"]["fields"]["level"][0],
        "must be one of off, error, warn, info, debug or trace"
    );
    assert_eq!(obs(&s).capture_level(), CaptureLevel::Info);

    // Unknown keys are field errors too.
    let unknown = s
        .app
        .post("/api/observability/level")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .cookie(OBS_COOKIE, &token)
        .json(json!({"level": "debug", "directives": "x"}))
        .await;
    assert_eq!(unknown.status().as_u16(), 400);
    assert_eq!(
        unknown.json()["error"]["fields"]["directives"],
        json!(["unknown field"])
    );

    let applied = s
        .app
        .post("/api/observability/level")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .with_cookies_from(&session_response)
        .json(json!({"level": "debug"}))
        .await;
    assert_eq!(applied.status().as_u16(), 200, "{:?}", applied.json());
    assert_eq!(applied.json()["capture_level"], "debug");
    assert_eq!(obs(&s).capture_level(), CaptureLevel::Debug);

    let status = s
        .app
        .get("/api/observability/status")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(status.json()["capture_level"], "debug");

    // The change is announced in-band with the request's trace id.
    let snapshot = obs(&s).snapshot(0);
    let record = snapshot.records.last().unwrap();
    assert_eq!(record.fields["outcome"], "capture_level_changed");
    assert!(
        record.trace_id.is_some(),
        "level record carries the request trace"
    );

    // Capture is now permissive enough for debug; tightening to error
    // still leaves the control record itself visible (bypass), while an
    // ordinary info record is filtered out of the ring.
    let lowered = s
        .app
        .post("/api/observability/level")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .with_cookies_from(&session_response)
        .json(json!({"level": "error"}))
        .await;
    assert_eq!(lowered.status().as_u16(), 200);
    let seq_with_control = obs(&s).snapshot(0).latest_seq;
    emit(&s, "Chat turn started", "started");
    assert_eq!(
        obs(&s).snapshot(0).latest_seq,
        seq_with_control,
        "info record below the error capture level is not recorded"
    );
}

#[tokio::test]
async fn genuine_turn_events_are_structured_sanitized_and_trace_correlated() {
    let s = setup(true);
    let (_session, _token) = mint_session(&s.app).await;

    // A failing turn: prompt marker and provider secret must appear nowhere.
    let failing = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "obs-fail-1", "text": "please __error__ now PROMPT-SECRET-MARKER"}))
        .await;
    assert_eq!(failing.status().as_u16(), 200);
    let fail_trace = failing.header("x-trace-id").unwrap().to_owned();
    let conversation = failing.header("x-chat-conversation").unwrap().to_owned();

    // A succeeding turn on a fresh conversation.
    let ok = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "obs-ok-1", "text": "hello"}))
        .await;
    assert_eq!(ok.status().as_u16(), 200);
    let ok_trace = ok.header("x-trace-id").unwrap().to_owned();

    let snapshot = obs(&s).snapshot(0);
    let rendered: Vec<String> = snapshot
        .records
        .iter()
        .map(|r| serde_json::to_string(r).unwrap())
        .collect();
    let joined = rendered.join("\n");
    assert!(
        !joined.contains("PROMPT-SECRET-MARKER"),
        "prompt leaked: {joined}"
    );
    assert!(
        !joined.contains("FAKE_SECRET_SHOULD_NOT_LEAK"),
        "provider secret leaked"
    );
    assert!(!joined.contains(&conversation), "conversation id leaked");
    assert!(!joined.contains("obs-fail-1"), "client turn_id leaked");
    assert!(!joined.contains("ses_fake"), "provider session leaked");

    let outcomes: Vec<&str> = snapshot
        .records
        .iter()
        .filter_map(|r| r.fields.get("outcome").and_then(Value::as_str))
        .collect();
    assert!(outcomes.contains(&"started"), "{outcomes:?}");
    assert!(outcomes.contains(&"provider_error"), "{outcomes:?}");
    assert!(outcomes.contains(&"ok"), "{outcomes:?}");

    // Trace correlation: each turn's terminal record carries that turn's
    // server-generated trace id, matching its chat response header.
    let failed_record = snapshot
        .records
        .iter()
        .find(|r| r.fields.get("outcome").and_then(Value::as_str) == Some("provider_error"))
        .expect("provider_error record");
    assert_eq!(failed_record.trace_id.as_deref(), Some(fail_trace.as_str()));
    let ok_record = snapshot
        .records
        .iter()
        .find(|r| r.fields.get("outcome").and_then(Value::as_str) == Some("ok"))
        .expect("ok record");
    assert_eq!(ok_record.trace_id.as_deref(), Some(ok_trace.as_str()));
}

#[tokio::test]
async fn bad_after_and_unknown_query_params_are_field_errors() {
    let s = setup(true);
    let (session_response, _token) = mint_session(&s.app).await;

    let bad_after = s
        .app
        .get("/api/observability/logs/stream?after=soon")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(bad_after.status().as_u16(), 400);
    assert_eq!(bad_after.json()["error"]["code"], "invalid_request");
    assert_eq!(
        bad_after.json()["error"]["fields"]["after"][0],
        "must be a non-negative integer"
    );

    let unknown = s
        .app
        .get("/api/observability/logs/stream?level=debug")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(unknown.status().as_u16(), 400);
    assert_eq!(
        unknown.json()["error"]["fields"]["level"],
        json!(["unknown field"])
    );
}
