//! HTTP integration tests for the loopback chat server.
//!
//! Every test runs the real Laravel router in-process against the offline
//! fake provider script (no model, no network, no OpenCode binary). The
//! fake's counters live in each conversation's scratch working directory,
//! which makes provider-session continuity and isolation observable purely
//! through the normalized SSE text.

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
use vaelstan_server::config::{BINDING_COOKIE, ChatConfig, ProviderKind};
use vaelstan_server::state::{ServiceState, TurnStatus};

const HOST: &str = "127.0.0.1:8000";
const ORIGIN: &str = "http://127.0.0.1:8000";

struct TestSetup {
    app: Application,
    state: Arc<ServiceState>,
    root: PathBuf,
    scratch: PathBuf,
}

impl Drop for TestSetup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn setup(turn_timeout_secs: u64) -> TestSetup {
    setup_with_ttl(turn_timeout_secs, 3_600)
}

fn setup_with_ttl(turn_timeout_secs: u64, conversation_ttl_secs: u64) -> TestSetup {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let root =
        std::env::temp_dir().join(format!("vaelstan-server-test-{}-{n}", std::process::id()));
    let ui_dir = root.join("ui");
    let scratch = root.join("scratch");
    fs::create_dir_all(ui_dir.join("_app/immutable")).unwrap();
    fs::create_dir_all(&scratch).unwrap();
    fs::write(
        ui_dir.join("index.html"),
        "<!doctype html><html><title>chat ui</title>INDEX</html>",
    )
    .unwrap();
    fs::write(ui_dir.join("_app/immutable/app.js"), "console.log('ui');").unwrap();
    // Outside the UI tree: traversal attempts must never reach this file.
    fs::write(root.join("secret.txt"), "TOPSECRET").unwrap();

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
        ui_dir: ui_dir.clone(),
        scratch_root: scratch.clone(),
        provider: ProviderKind::Fake { bin: fake_bin },
        turn_timeout: Duration::from_secs(turn_timeout_secs),
        conversation_ttl: Duration::from_secs(conversation_ttl_secs),
        obs_enabled: false,
        obs_capture_level: vaelstan_server::observability::CaptureLevel::Info,
        metrics: None,
    };
    let state = ServiceState::new(config.clone());
    let app = build_app(config, Arc::clone(&state));
    TestSetup {
        app,
        state,
        root,
        scratch,
    }
}

/// Parses normalized SSE text into `(event name, JSON data)` pairs.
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

fn delta_texts(events: &[(String, Value)]) -> Vec<String> {
    events
        .iter()
        .filter(|(name, _)| name == "delta")
        .map(|(_, v)| v["text"].as_str().unwrap_or_default().to_owned())
        .collect()
}

async fn post_turn(
    app: &Application,
    previous: Option<&TestResponse>,
    conversation: Option<&str>,
    turn_id: &str,
    text: &str,
) -> TestResponse {
    let mut body = json!({"turn_id": turn_id, "text": text});
    if let Some(conv) = conversation {
        body["conversation"] = json!(conv);
    }
    let mut req = app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN);
    if let Some(prev) = previous {
        req = req.with_cookies_from(prev);
    }
    req.json(body).await
}

fn conversation_of(response: &TestResponse) -> String {
    response
        .header("x-chat-conversation")
        .expect("conversation header present")
        .to_owned()
}

/// The `x-trace-id` response header: server-generated, 32 lowercase hex.
fn trace_header(response: &TestResponse) -> String {
    let trace = response
        .header("x-trace-id")
        .expect("trace header present")
        .to_owned();
    assert_eq!(trace.len(), 32, "trace id shape: {trace}");
    assert!(
        trace
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "trace id must be lowercase hex: {trace}"
    );
    trace
}

/// A pre-stream JSON error whose body `trace_id` matches its header.
fn assert_error_trace(response: &TestResponse) {
    let header_trace = trace_header(response);
    assert_eq!(
        response.json()["error"]["trace_id"].as_str(),
        Some(header_trace.as_str()),
        "body trace_id must mirror the header"
    );
}

#[tokio::test]
async fn streams_deltas_then_done_and_issues_conversation_and_cookie() {
    let s = setup(10);
    let response = post_turn(&s.app, None, None, "turn-1", "hello").await;

    assert_eq!(response.status().as_u16(), 200);
    response.assert_header("content-type", "text/event-stream");
    let conversation = conversation_of(&response);
    assert!(conversation.starts_with("chat_"), "{conversation}");
    assert!(
        response.cookie(BINDING_COOKIE).is_some(),
        "binding cookie must be set on first response"
    );
    let trace = trace_header(&response);

    let events = parse_sse(&response.text());
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["delta", "delta", "done"], "events: {:?}", events);
    let seqs: Vec<u64> = events
        .iter()
        .map(|(_, v)| v["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2, 3]);
    for (_, v) in &events {
        assert_eq!(v["conversation"], conversation);
        assert_eq!(v["turn_id"], "turn-1");
        assert!(v.get("kind").is_some());
        assert_eq!(
            v["trace_id"].as_str(),
            Some(trace.as_str()),
            "every payload carries the request trace: {v}"
        );
    }
    let texts = delta_texts(&events);
    assert!(texts[0].contains("ses_fake_1"), "{texts:?}");
    assert!(texts[0].contains("count=1"), "{texts:?}");
    assert_eq!(texts[1], "second-part");
    assert!(matches!(
        s.state
            .conversation(&conversation)
            .unwrap()
            .turn_status("turn-1"),
        Some(TurnStatus::Completed(_))
    ));
}

#[tokio::test]
async fn continuity_within_conversation_and_isolation_between_conversations() {
    let s = setup(10);

    let first = post_turn(&s.app, None, None, "t1", "hello").await;
    let conv_a = conversation_of(&first);
    let second = post_turn(&s.app, Some(&first), Some(&conv_a), "t2", "again").await;
    assert_eq!(second.status().as_u16(), 200);
    let texts = delta_texts(&parse_sse(&second.text()));
    assert!(
        texts[0].contains("ses_fake_1"),
        "same provider session: {texts:?}"
    );
    assert!(
        texts[0].contains("count=2"),
        "provider saw the second turn: {texts:?}"
    );

    // A different browser (no cookie jar) starts an isolated conversation.
    let other = post_turn(&s.app, None, None, "t1", "hello").await;
    let conv_b = conversation_of(&other);
    assert_ne!(conv_a, conv_b);
    let texts = delta_texts(&parse_sse(&other.text()));
    assert!(
        texts[0].contains("ses_fake_2"),
        "new provider session: {texts:?}"
    );
    assert!(texts[0].contains("count=1"), "fresh counter: {texts:?}");
}

#[tokio::test]
async fn duplicate_completed_turn_replays_without_rerunning_provider() {
    let s = setup(10);
    let first = post_turn(&s.app, None, None, "dup-1", "hello").await;
    let conv = conversation_of(&first);
    let first_text = first.text();
    let first_trace = trace_header(&first);

    let replay = post_turn(&s.app, Some(&first), Some(&conv), "dup-1", "hello").await;
    assert_eq!(replay.status().as_u16(), 200);
    assert_eq!(replay.text(), first_text, "replay must be byte-identical");
    assert_eq!(
        trace_header(&replay),
        first_trace,
        "replay reuses the original trace in the header, stable across replay"
    );

    // The provider did not run again: the next fresh turn is count=2, not 3.
    let next = post_turn(&s.app, Some(&first), Some(&conv), "dup-2", "hello").await;
    let texts = delta_texts(&parse_sse(&next.text()));
    assert!(texts[0].contains("count=2"), "{texts:?}");
}

#[tokio::test]
async fn turn_id_conflicts_and_failed_turn_ids_are_burned() {
    let s = setup(10);
    let first = post_turn(&s.app, None, None, "same-id", "hello").await;
    let conv = conversation_of(&first);

    let conflict = post_turn(
        &s.app,
        Some(&first),
        Some(&conv),
        "same-id",
        "different text",
    )
    .await;
    assert_eq!(conflict.status().as_u16(), 409);
    assert_eq!(conflict.json()["error"]["code"], "turn_id_reused");

    let failed = post_turn(
        &s.app,
        Some(&first),
        Some(&conv),
        "bad-1",
        "please __error__ now",
    )
    .await;
    assert_eq!(
        failed.status().as_u16(),
        200,
        "provider errors stream, not HTTP errors"
    );
    let events = parse_sse(&failed.text());
    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(events.last().unwrap().1["code"], "provider_error");

    let retry_same_id = post_turn(
        &s.app,
        Some(&first),
        Some(&conv),
        "bad-1",
        "please __error__ now",
    )
    .await;
    assert_eq!(retry_same_id.status().as_u16(), 409);
    assert_eq!(retry_same_id.json()["error"]["code"], "turn_failed");
}

#[tokio::test]
async fn malformed_provider_output_is_a_generic_error_event() {
    let s = setup(10);
    let response = post_turn(&s.app, None, None, "m1", "trigger __malformed__ please").await;
    assert_eq!(response.status().as_u16(), 200);
    let text = response.text();
    let events = parse_sse(&text);
    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(
        events.last().unwrap().1["code"],
        "malformed_provider_output"
    );
    let trace = trace_header(&response);
    for (_, v) in &events {
        assert_eq!(v["trace_id"].as_str(), Some(trace.as_str()));
    }
    // The in-stream error payload shape is exact and frozen.
    let mut keys: Vec<&str> = events
        .last()
        .unwrap()
        .1
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "code",
            "conversation",
            "kind",
            "message",
            "seq",
            "trace_id",
            "turn_id"
        ]
    );
    assert!(
        !text.contains("this is not json"),
        "raw provider output must not leak: {text}"
    );
}

#[tokio::test]
async fn provider_error_details_never_reach_the_browser() {
    let s = setup(10);
    let response = post_turn(&s.app, None, None, "e1", "trigger __error__ please").await;
    let text = response.text();
    assert!(
        !text.contains("FAKE_SECRET_SHOULD_NOT_LEAK"),
        "provider error leaked: {text}"
    );
    assert!(
        !text.contains("FakeError"),
        "provider error type leaked: {text}"
    );
    let events = parse_sse(&text);
    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(events.last().unwrap().1["code"], "provider_error");
    let trace = trace_header(&response);
    for (_, v) in &events {
        assert_eq!(v["trace_id"].as_str(), Some(trace.as_str()));
    }
}

#[tokio::test]
async fn disallowed_origin_host_and_missing_origin_are_forbidden() {
    let s = setup(10);
    let body = json!({"turn_id": "o1", "text": "hello"});

    let evil_origin = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", "https://evil.example")
        .json(body.clone())
        .await;
    assert_eq!(evil_origin.status().as_u16(), 403);
    assert_eq!(evil_origin.json()["error"]["code"], "forbidden_origin");

    // A non-loopback host name is rejected by Laravel's TrustHosts layer
    // (400) before the handler runs — but for `/api/*` the framework
    // rendering is rewritten into the shared JSON envelope (see the
    // README's framework-exceptions section), trace included.
    let evil_host = s
        .app
        .post("/api/chat/turns")
        .header("host", "evil.example:8000")
        .header("origin", ORIGIN)
        .json(body.clone())
        .await;
    assert_eq!(evil_host.status().as_u16(), 400);
    assert_eq!(evil_host.json()["error"]["code"], "invalid_request");
    assert_eq!(evil_host.json()["error"]["message"], "Invalid request.");
    assert_error_trace(&evil_host);

    // A trusted loopback name on the wrong port passes TrustHosts but is
    // refused by the handler's exact-authority check.
    let wrong_port = s
        .app
        .post("/api/chat/turns")
        .header("host", "127.0.0.1:9000")
        .header("origin", ORIGIN)
        .json(body.clone())
        .await;
    assert_eq!(wrong_port.status().as_u16(), 403);
    assert_eq!(wrong_port.json()["error"]["code"], "forbidden_origin");

    let no_origin = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .json(body)
        .await;
    assert_eq!(no_origin.status().as_u16(), 403);
    assert_eq!(no_origin.json()["error"]["code"], "forbidden_origin");
}

#[tokio::test]
async fn invalid_bodies_and_unknown_fields_are_rejected() {
    let s = setup(10);

    // Browser-supplied model/agent/session configuration is refused.
    let sneaky = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "x1", "text": "hi", "model": "other/model", "session": "ses_evil"}))
        .await;
    assert_eq!(sneaky.status().as_u16(), 400);
    assert_eq!(sneaky.json()["error"]["code"], "invalid_request");

    let empty_text = post_turn(&s.app, None, None, "x2", "   ").await;
    assert_eq!(empty_text.status().as_u16(), 400);

    let bad_turn_id = post_turn(&s.app, None, None, "has space", "hi").await;
    assert_eq!(bad_turn_id.status().as_u16(), 400);

    let not_json = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .body("{not json")
        .await;
    assert_eq!(not_json.status().as_u16(), 400);
    assert_eq!(not_json.json()["error"]["code"], "invalid_request");

    let too_long_text = "x".repeat(9_000);
    let long = post_turn(&s.app, None, None, "x3", &too_long_text).await;
    assert_eq!(long.status().as_u16(), 400);

    let big_body = format!("{{\"turn_id\":\"x4\",\"text\":\"{}\"}}", "y".repeat(40_000));
    let oversized = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .body(big_body)
        .await;
    assert_eq!(oversized.status().as_u16(), 413);
    assert_eq!(oversized.json()["error"]["code"], "payload_too_large");
}

#[tokio::test]
async fn conversation_binding_is_enforced() {
    let s = setup(10);
    let first = post_turn(&s.app, None, None, "b1", "hello").await;
    let conv = conversation_of(&first);

    // Another browser (no binding cookie) cannot continue it.
    let foreign = post_turn(&s.app, None, Some(&conv), "b2", "hello").await;
    assert_eq!(foreign.status().as_u16(), 403);
    assert_eq!(foreign.json()["error"]["code"], "conversation_forbidden");

    // A wrong cookie is equally refused.
    let wrong = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .cookie(BINDING_COOKIE, "deadbeef".repeat(8))
        .json(json!({"conversation": conv, "turn_id": "b3", "text": "hello"}))
        .await;
    assert_eq!(wrong.status().as_u16(), 403);

    // Unknown (well-formed) ids are 404, never created on demand.
    let unknown_id = format!("chat_{}", "0".repeat(32));
    let unknown = post_turn(&s.app, Some(&first), Some(&unknown_id), "b4", "hello").await;
    assert_eq!(unknown.status().as_u16(), 404);
    assert_eq!(unknown.json()["error"]["code"], "conversation_not_found");
}

#[tokio::test]
async fn static_ui_serving_spa_fallback_traversal_and_api_404() {
    let s = setup(10);

    let index = s.app.get("/").header("host", HOST).await;
    assert_eq!(index.status().as_u16(), 200);
    assert!(index.text().contains("INDEX"));
    index.assert_header("content-type", "text/html; charset=utf-8");

    let asset = s
        .app
        .get("/_app/immutable/app.js")
        .header("host", HOST)
        .await;
    assert_eq!(asset.status().as_u16(), 200);
    assert!(asset.text().contains("console.log"));
    asset.assert_header("content-type", "text/javascript; charset=utf-8");

    // SPA fallback for extensionless client routes.
    let spa = s.app.get("/some/client/route").header("host", HOST).await;
    assert_eq!(spa.status().as_u16(), 200);
    assert!(spa.text().contains("INDEX"));

    // Missing asset with extension: plain-text 404 (documented exception
    // to the JSON envelope — browsers get text, the body is exact).
    let missing = s.app.get("/missing.js").header("host", HOST).await;
    assert_eq!(missing.status().as_u16(), 404);
    assert_eq!(missing.text(), "Not found.");
    assert_eq!(
        missing.header("content-type"),
        Some("text/plain; charset=utf-8")
    );

    // Traversal never escapes the UI tree.
    for path in [
        "/%2e%2e/secret.txt",
        "/../secret.txt",
        "/_app/../../secret.txt",
    ] {
        let resp = s.app.get(path).header("host", HOST).await;
        assert_eq!(resp.status().as_u16(), 404, "path {path}");
        assert!(!resp.text().contains("TOPSECRET"), "path {path} leaked");
    }

    // Unknown API paths are JSON 404, not the SPA.
    let api = s.app.get("/api/nope").header("host", HOST).await;
    assert_eq!(api.status().as_u16(), 404);
    assert_eq!(api.json()["error"]["code"], "not_found");
    assert_error_trace(&api);

    // Bad Host is refused on static routes too (framework TrustHosts:
    // 400). Non-`/api/*` paths keep Laravel's default rendering — the
    // documented framework exception: no envelope, no trace id.
    let bad_host = s.app.get("/").header("host", "evil.example:8000").await;
    assert_eq!(bad_host.status().as_u16(), 400);
    assert!(
        !bad_host.text().contains("\"trace_id\""),
        "static framework errors are not rewritten: {}",
        bad_host.text()
    );
    // Trusted name, wrong port: the handler's exact-authority check (403).
    let wrong_port = s.app.get("/").header("host", "127.0.0.1:9000").await;
    assert_eq!(wrong_port.status().as_u16(), 403);
}

#[tokio::test]
async fn timeout_kills_the_provider_and_reports_a_timeout_error() {
    let s = setup(1);
    let response = tokio::time::timeout(
        Duration::from_secs(15),
        post_turn(&s.app, None, None, "slow-1", "please __sleep__ now"),
    )
    .await
    .expect("turn must finish (timeout) well within the harness bound");
    let events = parse_sse(&response.text());
    assert_eq!(events.last().unwrap().0, "error");
    assert_eq!(events.last().unwrap().1["code"], "timeout");
    assert_eq!(s.state.active_turn_count(), 0);
}

#[tokio::test]
async fn cancellation_kills_provider_releases_conversation_and_busy_conflicts() {
    let s = setup(10);
    let first = post_turn(&s.app, None, None, "c1", "hello").await;
    let conv_id = conversation_of(&first);
    let token = first.cookie(BINDING_COOKIE).expect("binding cookie");

    // Start a long-running turn over a raw streaming response.
    let body =
        json!({"conversation": conv_id, "turn_id": "sleep-1", "text": "please __sleep__ now"});
    let request = http::Request::post("http://127.0.0.1:8000/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .header("cookie", format!("{BINDING_COOKIE}={token}"))
        .body(laravel::axum::body::Body::from(body.to_string()))
        .unwrap();
    let response = s.app.clone().into_router().oneshot(request).await.unwrap();
    assert_eq!(response.status().as_u16(), 200);
    let mut stream = response.into_body().into_data_stream();
    let first_chunk = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("first chunk arrives")
        .expect("stream item")
        .expect("chunk ok");
    assert!(String::from_utf8_lossy(&first_chunk).contains("started"));

    // While it runs: the same conversation refuses new turns, and the same
    // turn_id reports busy rather than being re-executed.
    let busy_new = post_turn(&s.app, Some(&first), Some(&conv_id), "other", "hello").await;
    assert_eq!(busy_new.status().as_u16(), 409);
    assert_eq!(busy_new.json()["error"]["code"], "conversation_busy");
    let busy_dup = post_turn(
        &s.app,
        Some(&first),
        Some(&conv_id),
        "sleep-1",
        "please __sleep__ now",
    )
    .await;
    assert_eq!(busy_dup.status().as_u16(), 409);
    assert_eq!(busy_dup.json()["error"]["code"], "conversation_busy");

    // The fake recorded its pid; capture it before cancelling.
    let workdir = s.scratch.join(&conv_id);
    let pid_file = workdir.join("fake-sleep.pid");
    let pid: Option<u32> = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(contents) = tokio::fs::read_to_string(&pid_file).await
                && let Ok(pid) = contents.trim().parse::<u32>()
            {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .ok();

    // Client disconnect: drop the body mid-stream.
    drop(stream);

    // The turn is marked cancelled, capacity is released, and (on Linux)
    // the provider process is actually gone.
    let conv = s
        .state
        .conversation(&conv_id)
        .expect("conversation still exists");
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let cancelled = matches!(
                conv.turn_status("sleep-1"),
                Some(TurnStatus::Failed("cancelled"))
            );
            if cancelled && !conv.is_busy() && s.state.active_turn_count() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("turn cleanup after disconnect");
    #[cfg(target_os = "linux")]
    if let Some(pid) = pid {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if !Path::new(&format!("/proc/{pid}")).exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("provider process must be reaped/killed after cancel");
    }

    // The conversation is usable again on the same provider session:
    // hello (count=1), cancelled sleep (count=2), now count=3.
    let after = post_turn(&s.app, Some(&first), Some(&conv_id), "c2", "hello again").await;
    assert_eq!(after.status().as_u16(), 200);
    let texts = delta_texts(&parse_sse(&after.text()));
    assert!(texts[0].contains("ses_fake_1"), "{texts:?}");
    assert!(texts[0].contains("count=3"), "{texts:?}");
}

/// POSTs a raw JSON body to the chat endpoint with valid Host/Origin.
async fn post_raw(s: &TestSetup, raw: String) -> TestResponse {
    s.app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("content-type", "application/json")
        .body(raw)
        .await
}

fn scratch_dir_count(s: &TestSetup) -> usize {
    // Directories only: the fake provider also drops its session counter
    // file directly in the scratch root.
    fs::read_dir(&s.scratch)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .count()
}

#[tokio::test]
async fn validation_errors_name_the_offending_fields_without_echoing_values() {
    let s = setup(10);

    // Unknown fields are named, but their values never come back.
    let sneaky = post_raw(
        &s,
        r#"{"turn_id":"v1","text":"hi","model":"leak-me-not-12345","session":"ses_evil"}"#
            .to_owned(),
    )
    .await;
    assert_eq!(sneaky.status().as_u16(), 400);
    assert_eq!(sneaky.json()["error"]["code"], "invalid_request");
    assert_eq!(sneaky.json()["error"]["message"], "Invalid request.");
    assert_error_trace(&sneaky);
    let fields = &sneaky.json()["error"]["fields"];
    assert_eq!(fields["model"], json!(["unknown field"]));
    assert_eq!(fields["session"], json!(["unknown field"]));
    assert!(
        !sneaky.text().contains("leak-me-not-12345"),
        "submitted values must never echo: {}",
        sneaky.text()
    );

    // Wrong-typed fields are named per field.
    let wrong_types = post_raw(&s, r#"{"turn_id":987654321,"text":42}"#.to_owned()).await;
    assert_eq!(wrong_types.status().as_u16(), 400);
    let fields = &wrong_types.json()["error"]["fields"];
    assert_eq!(fields["turn_id"], json!(["must be a string"]));
    assert_eq!(fields["text"], json!(["must be a string"]));
    assert!(!wrong_types.text().contains("987654321"));

    // Missing required fields.
    let missing = post_raw(&s, "{}".to_owned()).await;
    assert_eq!(missing.status().as_u16(), 400);
    let fields = &missing.json()["error"]["fields"];
    assert_eq!(fields["turn_id"], json!(["is required"]));
    assert_eq!(fields["text"], json!(["is required"]));

    // Semantic rules: turn_id charset/length, empty and oversized text.
    let bad_turn_id = post_turn(&s.app, None, None, "has space", "hi").await;
    assert_eq!(bad_turn_id.status().as_u16(), 400);
    assert!(
        bad_turn_id.json()["error"]["fields"]["turn_id"][0]
            .as_str()
            .unwrap()
            .contains("must contain only")
    );
    let long_turn_id = post_turn(&s.app, None, None, &"a".repeat(129), "hi").await;
    assert!(
        long_turn_id.json()["error"]["fields"]["turn_id"][0]
            .as_str()
            .unwrap()
            .contains("128")
    );
    let empty_text = post_turn(&s.app, None, None, "x2", "   ").await;
    assert_eq!(
        empty_text.json()["error"]["fields"]["text"],
        json!(["must not be empty"])
    );
    let long_text = post_turn(&s.app, None, None, "x3", &"x".repeat(9_000)).await;
    assert_eq!(long_text.status().as_u16(), 400);
    assert!(
        long_text.json()["error"]["fields"]["text"][0]
            .as_str()
            .unwrap()
            .contains("8000")
    );
    assert!(
        !long_text.text().contains("xxxxxxxxxx"),
        "oversized prompt values must never echo"
    );

    // Malformed conversation shape is a field error, not a bare 400.
    let bad_conv = post_raw(
        &s,
        r#"{"conversation":"chat_nope","turn_id":"v2","text":"hi"}"#.to_owned(),
    )
    .await;
    assert_eq!(bad_conv.status().as_u16(), 400);
    assert_eq!(
        bad_conv.json()["error"]["fields"]["conversation"],
        json!(["must be a valid conversation id"])
    );

    // Duplicate keys are rejected per key (not last-wins).
    let duplicate = post_raw(
        &s,
        r#"{"turn_id":"a","turn_id":"b","text":"hi"}"#.to_owned(),
    )
    .await;
    assert_eq!(duplicate.status().as_u16(), 400);
    assert_eq!(
        duplicate.json()["error"]["fields"]["turn_id"],
        json!(["duplicate field"])
    );

    // Malformed JSON and trailing data: same 400 envelope, no fields.
    for raw in ["{not json", r#"{"turn_id":"t","text":"hi"} trailing"#] {
        let resp = post_raw(&s, raw.to_owned()).await;
        assert_eq!(resp.status().as_u16(), 400, "body: {raw}");
        assert_eq!(resp.json()["error"]["code"], "invalid_request");
        assert!(
            resp.json()["error"].get("fields").is_none(),
            "no field can be trusted in malformed JSON: {raw}"
        );
        assert_error_trace(&resp);
    }

    // A non-object JSON body reports the single `_body` field.
    let array = post_raw(&s, "[1,2,3]".to_owned()).await;
    assert_eq!(array.status().as_u16(), 400);
    assert_eq!(
        array.json()["error"]["fields"]["_body"],
        json!(["must be a JSON object"])
    );
}

#[tokio::test]
async fn explicit_null_conversation_starts_new_but_empty_string_is_invalid() {
    let s = setup(10);

    // `null` ≡ omitted for `conversation` (documented absence semantics):
    // a brand-new conversation is created and issued.
    let created = post_raw(
        &s,
        r#"{"conversation":null,"turn_id":"n1","text":"hello"}"#.to_owned(),
    )
    .await;
    assert_eq!(created.status().as_u16(), 200);
    assert!(conversation_of(&created).starts_with("chat_"));

    // `""` is present-and-invalid, never coerced to "new conversation".
    let empty = post_raw(
        &s,
        r#"{"conversation":"","turn_id":"n2","text":"hello"}"#.to_owned(),
    )
    .await;
    assert_eq!(empty.status().as_u16(), 400);
    assert_eq!(
        empty.json()["error"]["fields"]["conversation"],
        json!(["must be a valid conversation id"])
    );

    // `null` for required string fields is a wrong-type field error.
    let nulls = post_raw(&s, r#"{"turn_id":null,"text":null}"#.to_owned()).await;
    assert_eq!(nulls.status().as_u16(), 400);
    assert_eq!(
        nulls.json()["error"]["fields"]["turn_id"],
        json!(["must be a string"])
    );
    assert_eq!(
        nulls.json()["error"]["fields"]["text"],
        json!(["must be a string"])
    );
}

#[tokio::test]
async fn framework_413_for_api_paths_uses_the_json_envelope() {
    let s = setup(10);
    // Over the framework's own 2 MiB default: Laravel's routing layer
    // rejects before the handler runs. For `/api/*` the response is
    // still the shared envelope (rewritten by the errors hook).
    let big_body = format!(
        "{{\"turn_id\":\"big1\",\"text\":\"{}\"}}",
        "y".repeat(2_200_000)
    );
    let resp = post_raw(&s, big_body).await;
    assert_eq!(resp.status().as_u16(), 413, "body: {}", resp.text());
    assert_eq!(resp.json()["error"]["code"], "payload_too_large");
    assert_eq!(
        resp.json()["error"]["message"],
        "Request body is too large."
    );
    assert_error_trace(&resp);
}

#[tokio::test]
async fn expired_conversation_is_not_revived_by_direct_access() {
    let s = setup_with_ttl(10, 1);
    let first = post_turn(&s.app, None, None, "t1", "hello").await;
    let conv = conversation_of(&first);
    assert_eq!(s.state.sweep_and_count(), 1);

    // Idle past the 1s TTL: lookup enforces expiry itself and evicts —
    // the first post-expiry access is a 404, it does not reset the clock.
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    let revived = post_turn(&s.app, Some(&first), Some(&conv), "t2", "hello").await;
    assert_eq!(revived.status().as_u16(), 404);
    assert_eq!(revived.json()["error"]["code"], "conversation_not_found");
    assert_error_trace(&revived);
    assert_eq!(
        s.state.sweep_and_count(),
        0,
        "expired entry is evicted at lookup"
    );
}

#[tokio::test]
async fn global_capacity_refusal_creates_no_conversation() {
    let s = setup(10);

    // Occupy both global turn slots with sleeping fake turns.
    let mut streams = Vec::new();
    for i in 0..2 {
        let body = json!({"turn_id": format!("sleep-{i}"), "text": "please __sleep__ now"});
        let request = http::Request::post("http://127.0.0.1:8000/api/chat/turns")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .body(laravel::axum::body::Body::from(body.to_string()))
            .unwrap();
        let response = s.app.clone().into_router().oneshot(request).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        let mut stream = response.into_body().into_data_stream();
        let first_chunk = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("first chunk arrives")
            .expect("stream item")
            .expect("chunk ok");
        assert!(String::from_utf8_lossy(&first_chunk).contains("started"));
        streams.push(stream);
    }
    assert_eq!(s.state.active_turn_count(), 2);
    assert_eq!(scratch_dir_count(&s), 2);

    // A third, brand-new conversation is refused for capacity — and the
    // refusal leaks nothing: no registry slot, no scratch directory.
    let refused = post_turn(&s.app, None, None, "sleep-new", "hello").await;
    assert_eq!(refused.status().as_u16(), 429);
    assert_eq!(refused.json()["error"]["code"], "too_many_active_turns");
    assert_eq!(refused.header("retry-after"), Some("1"));
    assert_error_trace(&refused);
    assert_eq!(
        s.state.sweep_and_count(),
        2,
        "capacity refusal must not leak a conversation"
    );
    assert_eq!(
        scratch_dir_count(&s),
        2,
        "and must not leak its scratch dir"
    );

    drop(streams);
    tokio::time::timeout(Duration::from_secs(5), async {
        while s.state.active_turn_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("sleeping turns clean up after disconnect");
}

#[tokio::test]
async fn conversation_cap_refusal_creates_nothing_and_carries_retry_after() {
    let s = setup(10);
    for i in 0..32 {
        let resp = post_turn(&s.app, None, None, &format!("cap-{i}"), "hello").await;
        assert_eq!(resp.status().as_u16(), 200, "conversation #{i}");
    }
    assert_eq!(s.state.sweep_and_count(), 32);
    assert_eq!(scratch_dir_count(&s), 32);

    let refused = post_turn(&s.app, None, None, "cap-33", "hello").await;
    assert_eq!(refused.status().as_u16(), 503);
    assert_eq!(refused.json()["error"]["code"], "conversation_limit");
    assert_eq!(refused.header("retry-after"), Some("1"));
    assert_error_trace(&refused);
    assert_eq!(s.state.sweep_and_count(), 32, "no 33rd conversation exists");
    assert_eq!(
        scratch_dir_count(&s),
        32,
        "no 33rd scratch directory exists"
    );
}

#[tokio::test]
async fn evicted_turn_records_allow_turn_id_reuse_as_new() {
    let s = setup(10);
    let first = post_turn(&s.app, None, None, "evict-0", "first text").await;
    let conv = conversation_of(&first);
    // 33 records in one conversation: retention is 32, so `evict-0`'s
    // completed record is evicted by the 33rd insert.
    for i in 1..33 {
        let resp = post_turn(
            &s.app,
            Some(&first),
            Some(&conv),
            &format!("evict-{i}"),
            "hello",
        )
        .await;
        assert_eq!(resp.status().as_u16(), 200, "turn evict-{i}");
    }

    // Documented consequence of eviction: the evicted `turn_id` may be
    // reused as if new — different text is accepted (not 409) and the
    // provider runs again (count=34: 33 prior runs + this one).
    let reused = post_turn(&s.app, Some(&first), Some(&conv), "evict-0", "changed text").await;
    assert_eq!(reused.status().as_u16(), 200);
    let texts = delta_texts(&parse_sse(&reused.text()));
    assert!(texts[0].contains("count=34"), "{texts:?}");
}
