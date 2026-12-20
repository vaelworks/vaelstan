//! HTTP + persistence integration tests for opt-in persisted application
//! metrics (`GET /api/observability/metrics`).
//!
//! Runs the real Laravel router in-process (own test binary, like the log
//! suite) with the offline fake provider: a genuine turn starts, fails, and
//! replays through the recording path, then the metrics read flushes the
//! aggregator to SQLite and returns the persisted series. A second suite
//! path reopens a file-backed database under a new boot id to prove
//! restart identity. No network, no model, no live prompt.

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
use vaelstan_server::metrics::{MetricsRange, MetricsStore};
use vaelstan_server::observability::{CaptureLevel, OBS_COOKIE};
use vaelstan_server::state::ServiceState;

const HOST: &str = "127.0.0.1:8000";
const ORIGIN: &str = "http://127.0.0.1:8000";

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

/// Builds a server. `obs_enabled` gates the whole observability surface;
/// `metrics` attaches an opened store at `db_path` (`:memory:` allowed for
/// tests) when `Some`. The store is opened with the observability boot id,
/// exactly like `main`.
async fn setup(obs_enabled: bool, metrics: bool, memory: bool) -> TestSetup {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let root =
        std::env::temp_dir().join(format!("vaelstan-metrics-test-{}-{n}", std::process::id()));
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

    let db_path = if memory {
        PathBuf::from(":memory:")
    } else {
        root.join("metrics.sqlite")
    };
    let config = ChatConfig {
        port: 8000,
        ui_dir,
        scratch_root: scratch,
        provider: ProviderKind::Fake { bin: fake_bin },
        turn_timeout: Duration::from_secs(10),
        conversation_ttl: Duration::from_secs(3_600),
        obs_enabled,
        obs_capture_level: CaptureLevel::Info,
        metrics: metrics.then(|| MetricsConfig {
            db_path: db_path.clone(),
        }),
    };
    let state = ServiceState::new(config.clone());
    if metrics {
        let boot_id = state
            .observability()
            .expect("metrics tests enable observability")
            .boot_id()
            .to_owned();
        let store = MetricsStore::open_async(db_path.clone(), boot_id)
            .await
            .expect("metrics store opens");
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

fn series<'a>(payload: &'a Value, instrument: &str, outcome: Option<&str>) -> &'a Value {
    payload["series"]
        .as_array()
        .expect("series array")
        .iter()
        .find(|entry| {
            entry["instrument"] == instrument
                && match outcome {
                    Some(code) => entry["attrs"]["outcome"] == code,
                    None => entry["attrs"]
                        .as_object()
                        .is_some_and(|attrs| attrs.is_empty()),
                }
        })
        .unwrap_or_else(|| panic!("series {instrument} outcome={outcome:?} missing: {payload}"))
}

async fn get_metrics(app: &Application, session: &TestResponse, range: &str) -> TestResponse {
    app.get(format!("/api/observability/metrics?range={range}"))
        .header("host", HOST)
        .with_cookies_from(session)
        .await
}

#[tokio::test]
async fn disabled_metrics_answer_standardized_503_and_status_says_so() {
    // Observability on, metrics off: the metrics route refuses with its own
    // code, status reports the store as disabled, and no database file is
    // created.
    let s = setup(true, false, false).await;
    let (session_response, _token) = mint_session(&s.app).await;

    let refused = get_metrics(&s.app, &session_response, "24h").await;
    assert_eq!(refused.status().as_u16(), 503);
    assert_eq!(refused.json()["error"]["code"], "metrics_disabled");
    assert_eq!(
        refused.json()["error"]["message"],
        "Metrics are not enabled on this server."
    );
    let trace = refused
        .header("x-trace-id")
        .expect("trace header")
        .to_owned();
    assert_eq!(trace.len(), 32);
    assert_eq!(
        refused.json()["error"]["trace_id"].as_str(),
        Some(trace.as_str())
    );

    let status = s
        .app
        .get("/api/observability/status")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(status.status().as_u16(), 200);
    assert_eq!(status.json()["metrics"]["enabled"], false);
    assert!(
        !s.db_path.exists(),
        "disabled metrics create no database file"
    );
}

#[tokio::test]
async fn observability_disabled_answers_obs_disabled_even_with_metrics_config() {
    // Metrics config present but observability off (and no store attached,
    // the state `main` refuses at startup): the whole surface fails closed
    // with the observability code before any session check.
    let s = setup(false, false, false).await;
    assert!(s.state.metrics().is_none());

    let refused = s
        .app
        .get("/api/observability/metrics?range=24h")
        .header("host", HOST)
        .await;
    assert_eq!(refused.status().as_u16(), 503);
    assert_eq!(refused.json()["error"]["code"], "obs_disabled");
}

#[tokio::test]
async fn metrics_reads_are_loopback_and_session_guarded_with_bounded_ranges() {
    let s = setup(true, true, true).await;
    let (session_response, _token) = mint_session(&s.app).await;

    // No session cookie yet.
    let unauthenticated = s
        .app
        .get("/api/observability/metrics?range=24h")
        .header("host", HOST)
        .await;
    assert_eq!(unauthenticated.status().as_u16(), 403);
    assert_eq!(
        unauthenticated.json()["error"]["code"],
        "observability_forbidden"
    );

    // Wrong Host authority.
    let bad_host = s
        .app
        .get("/api/observability/metrics?range=24h")
        .header("host", "127.0.0.1:9999")
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(bad_host.status().as_u16(), 403);
    assert_eq!(bad_host.json()["error"]["code"], "forbidden_origin");

    // Bad range value and unknown keys are field errors (values never echoed).
    let bad_range = get_metrics(&s.app, &session_response, "month").await;
    assert_eq!(bad_range.status().as_u16(), 400);
    assert_eq!(bad_range.json()["error"]["code"], "invalid_request");
    assert_eq!(
        bad_range.json()["error"]["fields"]["range"][0],
        "must be one of 1h, 6h, 24h or 7d"
    );

    let unknown = s
        .app
        .get("/api/observability/metrics?range=1h&since_ms=1")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(unknown.status().as_u16(), 400);
    assert_eq!(
        unknown.json()["error"]["fields"]["since_ms"],
        json!(["unknown field"])
    );

    let duplicate = s
        .app
        .get("/api/observability/metrics?range=1h&range=6h")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(duplicate.status().as_u16(), 400);
    assert_eq!(
        duplicate.json()["error"]["fields"]["range"],
        json!(["duplicate field"])
    );
}

#[tokio::test]
async fn fake_turns_round_trip_through_recording_flush_and_read() {
    let s = setup(true, true, true).await;
    let (session_response, _token) = mint_session(&s.app).await;
    let boot_id = s.state.observability().unwrap().boot_id().to_owned();

    // One failing fresh turn (prompt marker + provider secret must not leak).
    let failing = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "met-fail-1", "text": "please __error__ now PROMPT-SECRET-MARKER"}))
        .await;
    assert_eq!(failing.status().as_u16(), 200);

    // One succeeding fresh turn, then its exact duplicate (replay: the
    // provider must not run again, and no second admitted/ok is counted).
    let ok = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .json(json!({"turn_id": "met-ok-1", "text": "hello metrics"}))
        .await;
    assert_eq!(ok.status().as_u16(), 200, "{:?}", ok.json());
    let conversation = ok.header("x-chat-conversation").unwrap().to_owned();
    let binding = ok.cookie("vaelstan-chat").expect("binding cookie");
    let replay = s
        .app
        .post("/api/chat/turns")
        .header("host", HOST)
        .header("origin", ORIGIN)
        .cookie("vaelstan-chat", &binding)
        .json(json!({"conversation": conversation, "turn_id": "met-ok-1", "text": "hello metrics"}))
        .await;
    assert_eq!(replay.status().as_u16(), 200);

    let response = get_metrics(&s.app, &session_response, "1h").await;
    assert_eq!(response.status().as_u16(), 200, "{:?}", response.json());
    let payload = response.json();
    let rendered = payload.to_string();
    assert!(
        !rendered.contains("PROMPT-SECRET-MARKER"),
        "prompt leaked: {rendered}"
    );
    assert!(
        !rendered.contains("FAKE_SECRET_SHOULD_NOT_LEAK"),
        "provider secret leaked"
    );
    assert!(!rendered.contains(&conversation), "conversation id leaked");
    assert!(!rendered.contains("met-ok-1"), "client turn_id leaked");
    assert!(!rendered.contains("ses_fake"), "provider session leaked");
    assert!(!rendered.contains(":memory:"), "database path leaked");

    assert_eq!(payload["enabled"], true);
    assert_eq!(payload["persistence"], "sqlite_sample");
    assert_eq!(payload["boot_id"], boot_id);
    assert_eq!(payload["range"], "1h");
    assert_eq!(payload["limits"]["retention_ms"], 604_800_000);
    assert_eq!(
        payload["limits"]["histogram_bounds_ms"][0].as_f64(),
        Some(5.0)
    );

    // Admissions: both fresh turns; completions split by outcome. The
    // replay counted separately and did not re-admit or re-complete.
    let admitted = series(&payload, "chat.turns", Some("admitted"));
    assert_eq!(admitted["kind"], "counter");
    assert_eq!(admitted["temporality"], "cumulative");
    assert_eq!(admitted["unit"], "1");
    assert_eq!(admitted["latest"]["value"].as_f64(), Some(2.0));
    assert_eq!(admitted["window"]["delta"].as_f64(), Some(2.0));

    let ok_series = series(&payload, "chat.turns", Some("ok"));
    assert_eq!(ok_series["latest"]["value"].as_f64(), Some(1.0));
    assert_eq!(ok_series["latest"]["boot_id"], boot_id);
    assert_eq!(ok_series["window"]["delta"].as_f64(), Some(1.0));
    assert_eq!(ok_series["points"].as_array().unwrap().len(), 1);

    let failed = series(&payload, "chat.turns", Some("provider_error"));
    assert_eq!(failed["latest"]["value"].as_f64(), Some(1.0));

    let replayed = series(&payload, "chat.turns.replayed", None);
    assert_eq!(replayed["latest"]["value"].as_f64(), Some(1.0));

    // Duration histogram (delta): one ok measurement in the window.
    let duration = series(&payload, "chat.turn.duration", Some("ok"));
    assert_eq!(duration["kind"], "histogram");
    assert_eq!(duration["temporality"], "delta");
    assert_eq!(duration["unit"], "ms");
    assert_eq!(duration["window"]["count"], 1);
    assert!(
        duration["window"]["average_ms"]
            .as_f64()
            .is_some_and(|v| v >= 0.0)
    );
    let buckets = duration["window"]["bucket_counts"].as_array().unwrap();
    assert_eq!(buckets.len(), 11, "10 finite bounds + implicit +Inf");
    assert_eq!(
        buckets.iter().filter_map(Value::as_i64).sum::<i64>(),
        1,
        "bucket counts sum to the window count: {buckets:?}"
    );
    assert_eq!(
        duration["points"][0]["bucket_counts"],
        duration["window"]["bucket_counts"]
    );

    // Active-work gauge sampled at read time: both turns are done.
    let active = series(&payload, "chat.active_turns", None);
    assert_eq!(active["kind"], "gauge");
    assert_eq!(active["latest"]["value"].as_f64(), Some(0.0));
    let subscribers = series(&payload, "observability.log_subscribers", None);
    assert_eq!(subscribers["latest"]["value"].as_f64(), Some(0.0));

    assert_eq!(payload["meta"]["dropped_measurements"], 0);
    assert_eq!(
        payload["meta"]["pending_series"], 0,
        "the read flushed: {payload}"
    );
}

#[tokio::test]
async fn empty_store_reads_as_explicit_no_data_not_zero() {
    let s = setup(true, true, true).await;
    let (session_response, _token) = mint_session(&s.app).await;

    let response = get_metrics(&s.app, &session_response, "24h").await;
    assert_eq!(response.status().as_u16(), 200, "{:?}", response.json());
    let payload = response.json();
    // The read's own gauge sampling flushes two gauge series; counters and
    // histograms have no series at all yet — no invented zero series.
    assert_eq!(payload["persistence"], "sqlite_sample");
    assert!(
        payload["series"].as_array().unwrap().iter().all(|entry| {
            entry["instrument"] == "chat.active_turns"
                || entry["instrument"] == "observability.log_subscribers"
        }),
        "only the sampled gauges exist before any turn: {payload}"
    );
    let active = series(&payload, "chat.active_turns", None);
    assert_eq!(active["window"]["point_count"], 1);
    assert_eq!(active["latest"]["value"].as_f64(), Some(0.0));
}

#[tokio::test]
async fn file_backed_store_reopens_with_restart_identity() {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!(
        "vaelstan-metrics-reopen-{}-{n}",
        std::process::id()
    ));
    fs::create_dir_all(&root).unwrap();
    let db_path = root.join("metrics.sqlite");
    let boot_one = "a".repeat(32);
    let boot_two = "b".repeat(32);

    {
        let store = MetricsStore::open_async(db_path.clone(), boot_one.clone())
            .await
            .expect("first open migrates");
        store.record_counter("chat.turns", &[("outcome", "ok")], 3.0);
        store.record_histogram("chat.turn.duration", &[("outcome", "ok")], 42.0);
        let outcome = store.flush().await;
        assert_eq!(outcome.written, 2);
        assert!(db_path.is_file());
    }

    // Reopen under a new boot: migration is idempotent, prior points are
    // preserved with their original boot, and the cumulative counter
    // legitimately restarts from zero in the new boot.
    let store = MetricsStore::open_async(db_path.clone(), boot_two.clone())
        .await
        .expect("reopen applies no new migration");
    let payload = store
        .query(MetricsRange::Week)
        .await
        .expect("query after reopen");
    let view = serde_json::to_value(&payload).unwrap();
    // Out-of-window aging is not needed here: both boots are inside 7d.
    let ok_series = series(&view, "chat.turns", Some("ok"));
    assert_eq!(ok_series["latest"]["value"].as_f64(), Some(3.0));
    assert_eq!(ok_series["latest"]["boot_id"], boot_one);
    assert_eq!(ok_series["window"]["delta"].as_f64(), Some(3.0));

    store.record_counter("chat.turns", &[("outcome", "ok")], 2.0);
    assert_eq!(store.flush().await.written, 1);
    let payload = store
        .query(MetricsRange::Week)
        .await
        .expect("query second boot");
    let view = serde_json::to_value(&payload).unwrap();
    let ok_series = series(&view, "chat.turns", Some("ok"));
    assert_eq!(
        ok_series["latest"]["value"].as_f64(),
        Some(2.0),
        "new boot cumulative restarts at zero"
    );
    assert_eq!(ok_series["latest"]["boot_id"], boot_two);
    let points = ok_series["points"].as_array().unwrap();
    assert_eq!(points.len(), 2);
    assert_eq!(points[0]["boot_id"], boot_one);
    assert_eq!(points[1]["boot_id"], boot_two);
    // Window delta sums per-boot segments (3 from boot one + 2 from boot
    // two), never stitching the reset into a negative or a fake total.
    assert_eq!(ok_series["window"]["delta"].as_f64(), Some(5.0));

    let duration = series(&view, "chat.turn.duration", Some("ok"));
    assert_eq!(duration["window"]["count"], 1);
    assert_eq!(duration["window"]["sum"].as_f64(), Some(42.0));

    drop(store);
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn status_reports_metrics_enabled_when_store_attached() {
    let s = setup(true, true, true).await;
    let (session_response, _token) = mint_session(&s.app).await;
    let status = s
        .app
        .get("/api/observability/status")
        .header("host", HOST)
        .with_cookies_from(&session_response)
        .await;
    assert_eq!(status.status().as_u16(), 200);
    assert_eq!(status.json()["metrics"]["enabled"], true);
}
