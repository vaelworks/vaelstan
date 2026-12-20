//! HTTP + persistence integration tests for the opt-in local trace/error
//! store (`GET /api/observability/traces`, `.../traces/<id>`,
//! `.../errors`) — migration v2 of the same SQLite sample store the
//! metrics suite covers.
//!
//! Runs the real Laravel router in-process (own test binary, like the
//! metrics suite) with the offline fake provider: a genuine turn starts,
//! fails, times out, and replays through the recording path, then the
//! session-guarded reads return the persisted traces/errors. No network,
//! no model, no live prompt.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use laravel::Application;
use laravel::testing::{MakesHttpRequests, TestResponse};
use serde_json::{Value, json};
use vaelstan_server::build_app;
use vaelstan_server::config::{ChatConfig, MetricsConfig, ProviderKind};
use vaelstan_server::metrics::MetricsStore;
use vaelstan_server::observability::{CaptureLevel, OBS_COOKIE};
use vaelstan_server::state::ServiceState;

const HOST: &str = "127.0.0.1:8000";
const ORIGIN: &str = "http://127.0.0.1:8000";
const EVIL_TRACE: &str = "0123456789abcdef0123456789abcdef";

struct TestSetup {
    app: Application,
    state: Arc<ServiceState>,
    root: PathBuf,
    db_path: PathBuf,
}

impl Drop for TestSetup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Builds a server over an explicit db path. `attach` opens the store
/// (file-backed unless `db_path` is `:memory:`) with the observability
/// boot id, exactly like `main`.
async fn setup_at(
    root: PathBuf,
    db_path: PathBuf,
    obs_enabled: bool,
    attach: bool,
    turn_timeout_secs: u64,
) -> TestSetup {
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
        turn_timeout: Duration::from_secs(turn_timeout_secs),
        conversation_ttl: Duration::from_secs(3_600),
        obs_enabled,
        obs_capture_level: CaptureLevel::Info,
        metrics: attach.then(|| MetricsConfig {
            db_path: db_path.clone(),
        }),
    };
    let state = ServiceState::new(config.clone());
    if attach {
        let boot_id = state
            .observability()
            .expect("trace tests enable observability")
            .boot_id()
            .to_owned();
        let store = MetricsStore::open_async(db_path.clone(), boot_id)
            .await
            .expect("trace store opens");
        assert!(state.attach_metrics(store));
    }
    let app = build_app(config, Arc::clone(&state));
    TestSetup {
        app,
        state,
        root,
        db_path,
    }
}

fn fresh_root(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "vaelstan-traces-test-{tag}-{}-{n}",
        std::process::id()
    ))
}

async fn setup(obs_enabled: bool, attach: bool, memory: bool) -> TestSetup {
    let root = fresh_root("main");
    let db_path = if memory {
        PathBuf::from(":memory:")
    } else {
        root.join("traces.sqlite")
    };
    setup_at(root, db_path, obs_enabled, attach, 10).await
}

/// Mints a session the way the page does and returns the response (for cookies).
async fn mint_session(app: &Application) -> TestResponse {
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
    let _token = response.cookie(OBS_COOKIE).expect("session cookie set");
    response
}

async fn get(app: &Application, session: &TestResponse, path: &str) -> TestResponse {
    app.get(path)
        .header("host", HOST)
        .with_cookies_from(session)
        .await
}

fn is_trace_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn trace_by_outcome<'a>(payload: &'a Value, outcome: &str) -> &'a Value {
    payload["traces"]
        .as_array()
        .expect("traces array")
        .iter()
        .find(|entry| entry["outcome"] == outcome)
        .unwrap_or_else(|| panic!("trace with outcome {outcome} missing: {payload}"))
}

#[tokio::test]
async fn disabled_store_answers_metrics_disabled_and_creates_no_file() {
    let s = setup(true, false, false).await;
    let session = mint_session(&s.app).await;
    for path in [
        "/api/observability/traces",
        "/api/observability/errors",
        &format!("/api/observability/traces/{EVIL_TRACE}"),
    ] {
        let refused = get(&s.app, &session, path).await;
        assert_eq!(refused.status().as_u16(), 503, "{path}");
        assert_eq!(
            refused.json()["error"]["code"],
            "metrics_disabled",
            "{path}"
        );
    }
    assert!(
        !s.db_path.exists(),
        "disabled traces create no database file"
    );

    // Observability off entirely wins over the store gate.
    let off = setup(false, false, false).await;
    let refused = off
        .app
        .get("/api/observability/traces")
        .header("host", HOST)
        .await;
    assert_eq!(refused.status().as_u16(), 503);
    assert_eq!(refused.json()["error"]["code"], "obs_disabled");
}

#[tokio::test]
async fn trace_reads_are_session_guarded_and_bounded() {
    let s = setup(true, true, true).await;
    let session = mint_session(&s.app).await;

    let unauthenticated = s
        .app
        .get("/api/observability/traces")
        .header("host", HOST)
        .await;
    assert_eq!(unauthenticated.status().as_u16(), 403);
    assert_eq!(
        unauthenticated.json()["error"]["code"],
        "observability_forbidden"
    );

    let bad_host = s
        .app
        .get("/api/observability/traces")
        .header("host", "127.0.0.1:9999")
        .with_cookies_from(&session)
        .await;
    assert_eq!(bad_host.status().as_u16(), 403);
    assert_eq!(bad_host.json()["error"]["code"], "forbidden_origin");

    // Bounded, typed query validation (values never echoed).
    for (path, field) in [
        ("/api/observability/traces?limit=0", "limit"),
        ("/api/observability/traces?limit=101", "limit"),
        ("/api/observability/traces?limit=abc", "limit"),
        ("/api/observability/traces?since_ms=1", "since_ms"),
        ("/api/observability/errors?trace_id=xyz", "trace_id"),
        ("/api/observability/errors?trace_id=0123", "trace_id"),
    ] {
        let refused = get(&s.app, &session, path).await;
        assert_eq!(
            refused.status().as_u16(),
            400,
            "{path}: {:?}",
            refused.json()
        );
        assert_eq!(refused.json()["error"]["code"], "invalid_request", "{path}");
        assert!(
            refused.json()["error"]["fields"][field].is_array(),
            "{path} should name field {field}: {:?}",
            refused.json()
        );
    }

    let duplicate = get(
        &s.app,
        &session,
        "/api/observability/errors?limit=1&limit=2",
    )
    .await;
    assert_eq!(duplicate.status().as_u16(), 400);
    assert_eq!(
        duplicate.json()["error"]["fields"]["limit"],
        json!(["duplicate field"])
    );

    // Malformed detail id is a field error; a well-formed unknown id is the
    // typed 404.
    let malformed = get(&s.app, &session, "/api/observability/traces/not-hex").await;
    assert_eq!(malformed.status().as_u16(), 400);
    assert_eq!(
        malformed.json()["error"]["fields"]["trace_id"][0],
        "must be a 32-character lowercase hex trace id"
    );
    let unknown = get(
        &s.app,
        &session,
        &format!("/api/observability/traces/{EVIL_TRACE}"),
    )
    .await;
    assert_eq!(unknown.status().as_u16(), 404);
    assert_eq!(unknown.json()["error"]["code"], "trace_not_found");

    // Empty store reads as explicit empty lists, never invented rows.
    let traces = get(&s.app, &session, "/api/observability/traces").await;
    assert_eq!(traces.status().as_u16(), 200, "{:?}", traces.json());
    assert_eq!(traces.json()["traces"], json!([]));
    let errors = get(&s.app, &session, "/api/observability/errors").await;
    assert_eq!(errors.json()["errors"], json!([]));
}

#[tokio::test]
async fn fake_turns_record_traces_errors_and_replay_adds_no_spans() {
    let s = setup(true, true, true).await;
    let session = mint_session(&s.app).await;

    // One succeeding turn whose client tries hard to smuggle correlation
    // baggage in: an inbound traceparent + x-trace-id (never trusted) and
    // approved baggage ui.area=chat. The server trace must be its own.
    let ok = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header(
            "traceparent",
            format!("00-{EVIL_TRACE}-0123456789abcdef-01"),
        )
        .header("x-trace-id", EVIL_TRACE)
        .header("baggage", "ui.area=chat")
        .json(json!({"turn_id": "trace-ok-1", "text": "hello traces"}))
        .await;
    assert_eq!(ok.status().as_u16(), 200, "{:?}", ok.json());
    let ok_conversation = ok.header("x-chat-conversation").unwrap().to_owned();
    let ok_binding = ok.cookie("vaelstan-chat").expect("binding cookie");
    let ok_trace = ok.header("x-trace-id").expect("trace header").to_owned();
    assert!(is_trace_id(&ok_trace), "server trace id: {ok_trace}");
    assert_ne!(
        ok_trace, EVIL_TRACE,
        "inbound trace id must never be adopted"
    );

    // One failing turn: prompt marker + provider secret must not leak, and
    // baggage carrying an unapproved member is dropped wholesale.
    let failing = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header("baggage", "ui.area=workspace, tenant=PROMPT-SECRET-MARKER")
        .json(
            json!({"turn_id": "trace-fail-1", "text": "please __error__ now PROMPT-SECRET-MARKER"}),
        )
        .await;
    assert_eq!(failing.status().as_u16(), 200);
    let fail_trace = failing
        .header("x-trace-id")
        .expect("trace header")
        .to_owned();
    assert!(is_trace_id(&fail_trace));
    assert_ne!(fail_trace, ok_trace);

    let listed = get(&s.app, &session, "/api/observability/traces?limit=10").await;
    assert_eq!(listed.status().as_u16(), 200, "{:?}", listed.json());
    let payload = listed.json();
    let rendered = payload.to_string();
    for secret in [
        "PROMPT-SECRET-MARKER",
        "FAKE_SECRET_SHOULD_NOT_LEAK",
        "ses_fake",
        "trace-ok-1",
        "trace-fail-1",
        &ok_conversation,
        EVIL_TRACE,
        ":memory:",
    ] {
        assert!(!rendered.contains(secret), "leaked {secret}: {rendered}");
    }
    assert_eq!(payload["persistence"], "sqlite_sample");
    assert_eq!(payload["traces"].as_array().unwrap().len(), 2);

    let ok_entry = payload["traces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["trace_id"] == ok_trace)
        .expect("ok trace listed under the server-generated id");
    assert_eq!(ok_entry["outcome"], "ok");
    assert_eq!(ok_entry["status_code"], "ok");
    assert_eq!(ok_entry["span_count"], 2);
    assert_eq!(ok_entry["error_count"], 0);
    assert!(
        ok_entry["duration_ms"].as_i64().is_some_and(|d| d >= 0),
        "duration recorded: {ok_entry}"
    );

    let fail_entry = trace_by_outcome(&payload, "provider_error");
    assert_eq!(fail_entry["trace_id"], fail_trace);
    assert_eq!(fail_entry["status_code"], "error");
    assert_eq!(fail_entry["span_count"], 2);
    assert_eq!(fail_entry["error_count"], 1);

    // Detail for the ok trace: root + child spans, approved baggage only,
    // child nested inside the root window.
    let ok_detail = get(
        &s.app,
        &session,
        &format!("/api/observability/traces/{ok_trace}"),
    )
    .await;
    assert_eq!(ok_detail.status().as_u16(), 200, "{:?}", ok_detail.json());
    let detail = ok_detail.json();
    assert_eq!(detail["baggage"], json!({"ui.area": "chat"}));
    assert_eq!(detail["errors"], json!([]));
    let spans = detail["spans"].as_array().unwrap();
    assert_eq!(spans.len(), 2);
    let root = &spans[0];
    let child = &spans[1];
    assert_eq!(root["name"], "chat.turn");
    assert_eq!(root["kind"], "server");
    assert_eq!(root["parent_span_id"], Value::Null);
    assert_eq!(child["name"], "provider.run");
    assert_eq!(child["parent_span_id"], root["span_id"]);
    assert!(root["span_id"].as_str().unwrap().len() == 16);
    assert!(
        child["start_at_ms"].as_i64().unwrap() >= root["start_at_ms"].as_i64().unwrap(),
        "child starts inside root: {spans:?}"
    );
    assert_eq!(
        child["end_at_ms"], root["end_at_ms"],
        "both spans end at the terminal outcome"
    );
    assert_eq!(root["baggage"], json!({"ui.area": "chat"}));
    assert_eq!(root["status_code_detail"], Value::Null);

    // Detail for the failed trace: correlated error row, wholesale-dropped
    // baggage (the unapproved member poisons the header), generic message.
    let fail_detail = get(
        &s.app,
        &session,
        &format!("/api/observability/traces/{fail_trace}"),
    )
    .await;
    let detail = fail_detail.json();
    assert_eq!(detail["baggage"], json!({}));
    assert_eq!(detail["spans"][0]["status_code"], "error");
    assert_eq!(detail["spans"][0]["status_code_detail"], "provider_error");
    assert_eq!(detail["spans"][1]["status_code_detail"], "provider_error");
    let errors = detail["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], "provider_error");
    assert_eq!(errors[0]["message"], "The provider failed.");
    assert_eq!(errors[0]["route"], "/api/chat/turns");
    assert_eq!(errors[0]["trace_id"], fail_trace);
    assert_eq!(errors[0]["span_id"], detail["spans"][0]["span_id"]);
    let rendered = detail.to_string();
    assert!(
        !rendered.contains("PROMPT-SECRET-MARKER"),
        "prompt leaked: {rendered}"
    );
    assert!(
        !rendered.contains("FAKE_SECRET_SHOULD_NOT_LEAK"),
        "provider secret leaked"
    );
    assert!(
        !rendered.contains("tenant"),
        "raw baggage leaked: {rendered}"
    );

    // Errors list: unfiltered finds the row; filtered by the ok trace none.
    let all = get(&s.app, &session, "/api/observability/errors?limit=10").await;
    assert_eq!(all.json()["errors"].as_array().unwrap().len(), 1);
    assert_eq!(all.json()["errors"][0]["trace_id"], fail_trace);
    let filtered_ok = get(
        &s.app,
        &session,
        &format!("/api/observability/errors?trace_id={ok_trace}"),
    )
    .await;
    assert_eq!(filtered_ok.json()["errors"], json!([]));
    let filtered_fail = get(
        &s.app,
        &session,
        &format!("/api/observability/errors?trace_id={fail_trace}"),
    )
    .await;
    assert_eq!(filtered_fail.json()["errors"].as_array().unwrap().len(), 1);

    // Duplicate replay of the ok turn: byte-identical payloads, original
    // trace kept, and NO new spans (list and detail counts unchanged).
    let replay = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .cookie("vaelstan-chat", &ok_binding)
        .json(json!({"conversation": ok_conversation, "turn_id": "trace-ok-1", "text": "hello traces"}))
        .await;
    assert_eq!(replay.status().as_u16(), 200);
    assert_eq!(
        replay.header("x-trace-id").map(|v| v.to_owned()),
        Some(ok_trace.clone()),
        "replay keeps the original trace"
    );
    let after = get(&s.app, &session, "/api/observability/traces?limit=10").await;
    assert_eq!(
        after.json()["traces"].as_array().unwrap().len(),
        2,
        "replay recorded no new trace: {:?}",
        after.json()
    );
    let detail_after = get(
        &s.app,
        &session,
        &format!("/api/observability/traces/{ok_trace}"),
    )
    .await;
    assert_eq!(detail_after.json()["spans"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn timed_out_turn_records_timeout_trace_and_error() {
    let root = fresh_root("timeout");
    let s = setup_at(root, PathBuf::from(":memory:"), true, true, 1).await;
    let session = mint_session(&s.app).await;

    let sleeping = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "trace-sleep-1", "text": "please __sleep__"}))
        .await;
    assert_eq!(sleeping.status().as_u16(), 200);
    let trace = sleeping
        .header("x-trace-id")
        .expect("trace header")
        .to_owned();

    let listed = get(&s.app, &session, "/api/observability/traces").await;
    let listed_json = listed.json();
    let entry = trace_by_outcome(&listed_json, "timeout");
    assert_eq!(entry["trace_id"], trace);
    assert!(
        entry["duration_ms"].as_i64().is_some_and(|d| d >= 900),
        "the 1s deadline is inside the root duration: {entry}"
    );
    let errors = get(&s.app, &session, "/api/observability/errors").await;
    assert_eq!(errors.json()["errors"].as_array().unwrap().len(), 1);
    assert_eq!(errors.json()["errors"][0]["code"], "timeout");
    assert_eq!(
        errors.json()["errors"][0]["message"],
        "The request timed out."
    );
}

#[tokio::test]
async fn file_backed_traces_survive_reopen_under_a_new_boot() {
    let root = fresh_root("reopen");
    // The database lives outside both setup roots: TestSetup::drop removes
    // its own root (scratch/UI), which must not take the reopen file with it.
    let data_root = fresh_root("reopen-data");
    fs::create_dir_all(&data_root).unwrap();
    let db_path = data_root.join("traces.sqlite");
    let trace_id;
    let first_boot;
    {
        let s = setup_at(root.clone(), db_path.clone(), true, true, 10).await;
        let session = mint_session(&s.app).await;
        first_boot = s.state.observability().unwrap().boot_id().to_owned();
        let ok = s
            .app
            .post("/api/chat/turns")
            .header("host", HOST)
            .header("origin", ORIGIN)
            .header("baggage", "ui.area=diagnostics")
            .json(json!({"turn_id": "trace-reopen-1", "text": "hello reopen"}))
            .await;
        assert_eq!(ok.status().as_u16(), 200);
        trace_id = ok.header("x-trace-id").expect("trace header").to_owned();
        let listed = get(&s.app, &session, "/api/observability/traces").await;
        assert_eq!(listed.json()["traces"].as_array().unwrap().len(), 1);
        assert!(db_path.is_file());
    }

    // Reopen the same file under a new process boot (fresh state, fresh
    // scratch/UI dirs in a sibling root): the trace survives with its
    // original boot id stamped on it.
    let root_two = fresh_root("reopen2");
    let s = setup_at(root_two, db_path.clone(), true, true, 10).await;
    let second_boot = s.state.observability().unwrap().boot_id().to_owned();
    assert_ne!(first_boot, second_boot);
    let session = mint_session(&s.app).await;
    let listed = get(&s.app, &session, "/api/observability/traces").await;
    let traces = listed.json()["traces"].as_array().unwrap().clone();
    assert_eq!(
        traces.len(),
        1,
        "trace survived reopen: {:?}",
        listed.json()
    );
    assert_eq!(traces[0]["trace_id"], trace_id);
    assert_eq!(traces[0]["boot_id"], first_boot);
    let detail = get(
        &s.app,
        &session,
        &format!("/api/observability/traces/{trace_id}"),
    )
    .await;
    assert_eq!(detail.json()["baggage"], json!({"ui.area": "diagnostics"}));
    assert_eq!(detail.json()["spans"].as_array().unwrap().len(), 2);
    let _ = fs::remove_dir_all(&data_root);
}
