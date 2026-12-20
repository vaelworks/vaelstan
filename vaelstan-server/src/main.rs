//! `vaelstan-server` entry point: loopback chat sample backend.
//!
//! Configuration comes from the operator's environment only (see the crate
//! README). Startup fails closed — exit code 2 with a generic message on
//! stderr — when the UI tree or scratch root is unusable, the provider
//! selection is invalid, or (in OpenCode mode) the seeded deny-all agent
//! cannot be verified through `opencode debug agents`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

use vaelstan_server::config::{
    AGENT_FILE, CONVERSATION_TTL_SECS, ChatConfig, DEFAULT_PORT, DEFAULT_TURN_TIMEOUT_SECS,
    MAX_TURN_TIMEOUT_SECS, MIN_TURN_TIMEOUT_SECS, MetricsConfig, ProviderKind,
};
use vaelstan_server::provider::deny_all_effective;
use vaelstan_server::state::ServiceState;

const USAGE: &str = "\
vaelstan-server — loopback-only local coding chat sample backend

Usage: vaelstan-server [--help]

Configuration (environment, operator-side only):
  VAELSTAN_CHAT_PORT            Loopback port (default 8000)
  VAELSTAN_UI_DIR               Built UI directory (default ui/build)
  VAELSTAN_CHAT_PROVIDER        opencode (default) | fake (tests only)
  VAELSTAN_CHAT_FAKE_BIN        Fake provider executable (fake mode)
  VAELSTAN_OPENCODE_BIN         OpenCode executable (default opencode)
  VAELSTAN_CHAT_SCRATCH_DIR     Per-conversation scratch root (required for opencode)
  VAELSTAN_CHAT_TURN_TIMEOUT_SECS  Per-turn deadline seconds (default 120)
  VAELSTAN_OBS_ENABLED            Enable local log streaming (default off)
  VAELSTAN_OBS_LEVEL              Initial capture level (default info)
  VAELSTAN_OBS_METRICS_ENABLED    Enable persisted metrics (default off; requires OBS_ENABLED)
  VAELSTAN_OBS_METRICS_DB         Metrics SQLite file path (required when metrics on)

The server binds 127.0.0.1 only. See vaelstan-server/README.md.
";

fn fail(message: &str) -> ExitCode {
    eprintln!("vaelstan-server: {message}");
    ExitCode::from(2)
}

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Canonicalises a configured directory or fails closed.
fn require_dir(path: &Path, what: &str) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|_| format!("{what} is not an accessible directory"))?;
    if !canonical.is_dir() {
        return Err(format!("{what} is not a directory"));
    }
    Ok(canonical)
}

/// Checks the operator scratch root cannot overlap the served UI tree and
/// is not the filesystem root.
fn check_scratch(scratch: &Path, ui_dir: &Path) -> Result<(), String> {
    if scratch == Path::new("/") {
        return Err("scratch directory must not be the filesystem root".to_owned());
    }
    if scratch == ui_dir || ui_dir.starts_with(scratch) {
        return Err("scratch directory must not contain the served UI directory".to_owned());
    }
    Ok(())
}

/// Validates the operator metrics database path: an explicit absolute file
/// path whose parent directory exists, outside the served UI tree, and not
/// the filesystem root. The file itself is created by the SQLite open; an
/// existing directory at the path refuses startup. The path is never echoed
/// in the returned message.
fn require_metrics_db(path: &Path, ui_dir: &Path) -> Result<PathBuf, String> {
    let invalid = || "metrics database configuration is invalid".to_owned();
    if !path.is_absolute() {
        return Err(invalid());
    }
    let file_name = path.file_name().ok_or_else(invalid)?;
    if file_name.is_empty() || file_name == ".." {
        return Err(invalid());
    }
    let parent = path.parent().ok_or_else(invalid)?;
    let canonical_parent = parent.canonicalize().map_err(|_| invalid())?;
    if !canonical_parent.is_dir() {
        return Err(invalid());
    }
    let resolved = canonical_parent.join(file_name);
    if resolved == Path::new("/") || resolved.starts_with(ui_dir) {
        return Err(invalid());
    }
    if resolved.exists() && !resolved.is_file() {
        return Err(invalid());
    }
    Ok(resolved)
}

/// Verifies, through the real CLI, that the seeded `chat` agent resolves to
/// an effective deny-all permission set in a probe scratch directory.
/// Runs no prompt and captures/discards all output.
fn verify_opencode_isolation(bin: &Path, scratch_root: &Path) -> Result<(), String> {
    let probe = scratch_root.join(".startup-probe");
    let agent_dir = probe.join(".opencode").join("agents");
    let cleanup = || {
        let _ = std::fs::remove_dir_all(&probe);
    };
    if std::fs::create_dir_all(&agent_dir).is_err()
        || std::fs::write(agent_dir.join("chat.md"), AGENT_FILE).is_err()
    {
        cleanup();
        return Err("could not prepare the OpenCode isolation probe directory".to_owned());
    }
    let spawned = Command::new(bin)
        .args(["debug", "agents"])
        .current_dir(&probe)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(_) => {
            cleanup();
            return Err(
                "OpenCode executable could not be started for isolation verification".to_owned(),
            );
        }
    };
    let mut out: Vec<u8> = Vec::new();
    let read_ok = child
        .stdout
        .take()
        .map(|mut stdout| {
            // Bounded capture: the agent list for this machine is well
            // under the cap; anything larger fails closed.
            let mut limited = stdout.by_ref().take(4 * 1024 * 1024);
            limited.read_to_end(&mut out).is_ok()
        })
        .unwrap_or(false);
    let waited = wait_bounded(&mut child, Duration::from_secs(20));
    cleanup();
    let _ = read_ok;
    match waited {
        Some(status) if status.success() => {}
        _ => {
            return Err("OpenCode isolation verification did not complete successfully".to_owned());
        }
    }
    let text = String::from_utf8_lossy(&out);
    if !deny_all_effective(&text) {
        return Err(
            "the seeded chat agent is not effectively deny-all under the local OpenCode configuration"
                .to_owned(),
        );
    }
    Ok(())
}

fn wait_bounded(
    child: &mut std::process::Child,
    limit: Duration,
) -> Option<std::process::ExitStatus> {
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if start.elapsed() > limit {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => return None,
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }

    // A non-loopback SERVER_HOST in the environment is an operator error
    // for this loopback-only sample; refuse rather than silently override
    // a value that suggests a different deployment intent.
    if let Some(host) = env_var("SERVER_HOST") {
        let host = host.trim().to_ascii_lowercase();
        if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
            return fail("SERVER_HOST must name a loopback address for this server");
        }
    }

    let port: u16 = match env_var("VAELSTAN_CHAT_PORT").or_else(|| env_var("SERVER_PORT")) {
        Some(v) => match v.trim().parse() {
            Ok(0) | Err(_) => return fail("port configuration is invalid"),
            Ok(port) => port,
        },
        None => DEFAULT_PORT,
    };

    let ui_dir_raw =
        PathBuf::from(env_var("VAELSTAN_UI_DIR").unwrap_or_else(|| "ui/build".to_owned()));
    let ui_dir = match require_dir(&ui_dir_raw, "UI directory") {
        Ok(dir) => dir,
        Err(e) => return fail(&e),
    };
    if !ui_dir.join("index.html").is_file() {
        return fail("UI directory does not contain index.html");
    }

    let timeout_secs: u64 = match env_var("VAELSTAN_CHAT_TURN_TIMEOUT_SECS") {
        Some(v) => match v.trim().parse::<u64>() {
            Ok(secs) if (MIN_TURN_TIMEOUT_SECS..=MAX_TURN_TIMEOUT_SECS).contains(&secs) => secs,
            _ => return fail("turn timeout configuration is invalid"),
        },
        None => DEFAULT_TURN_TIMEOUT_SECS,
    };

    let provider_name = env_var("VAELSTAN_CHAT_PROVIDER").unwrap_or_else(|| "opencode".to_owned());
    let provider = match provider_name.trim().to_ascii_lowercase().as_str() {
        "opencode" => ProviderKind::Opencode {
            bin: PathBuf::from(
                env_var("VAELSTAN_OPENCODE_BIN").unwrap_or_else(|| "opencode".to_owned()),
            ),
        },
        "fake" => {
            let Some(bin) = env_var("VAELSTAN_CHAT_FAKE_BIN") else {
                return fail("fake provider mode requires VAELSTAN_CHAT_FAKE_BIN");
            };
            let bin_path = PathBuf::from(bin);
            if !bin_path.is_file() {
                return fail("fake provider executable is not a file");
            }
            eprintln!(
                "vaelstan-server: WARNING fake provider enabled (offline tests only; never production)"
            );
            ProviderKind::Fake { bin: bin_path }
        }
        _ => return fail("VAELSTAN_CHAT_PROVIDER must be opencode or fake"),
    };

    let scratch_raw = match env_var("VAELSTAN_CHAT_SCRATCH_DIR") {
        Some(v) => PathBuf::from(v),
        None => {
            return fail("VAELSTAN_CHAT_SCRATCH_DIR is required");
        }
    };
    let scratch_root = match require_dir(&scratch_raw, "scratch directory") {
        Ok(dir) => dir,
        Err(e) => return fail(&e),
    };
    if let Err(e) = check_scratch(&scratch_root, &ui_dir) {
        return fail(&e);
    }

    if let ProviderKind::Opencode { bin } = &provider
        && let Err(e) = verify_opencode_isolation(bin, &scratch_root)
    {
        return fail(&e);
    }

    // Opt-in local log streaming. No token/secret is read for it: access
    // is exact loopback Host/Origin plus a server-issued session cookie.
    // Any unparsable value fails closed, like every other setting here.
    let obs_enabled = match env_var("VAELSTAN_OBS_ENABLED") {
        None => false,
        Some(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => true,
            "0" | "false" | "off" | "no" => false,
            _ => return fail("observability configuration is invalid"),
        },
    };
    let obs_capture_level = match env_var("VAELSTAN_OBS_LEVEL") {
        None => vaelstan_server::observability::CaptureLevel::Info,
        Some(v) => match vaelstan_server::observability::CaptureLevel::parse(&v) {
            Some(level) => level,
            None => return fail("observability configuration is invalid"),
        },
    };

    // Opt-in persisted metrics: a second, separate gate. It requires log
    // streaming (the session guards are shared) and an explicit operator
    // database path. Anything else fails closed before serving.
    let metrics_enabled = match env_var("VAELSTAN_OBS_METRICS_ENABLED") {
        None => false,
        Some(v) => match v.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => true,
            "0" | "false" | "off" | "no" => false,
            _ => return fail("metrics configuration is invalid"),
        },
    };
    let metrics = if metrics_enabled {
        if !obs_enabled {
            return fail("metrics configuration is invalid");
        }
        let Some(db_raw) = env_var("VAELSTAN_OBS_METRICS_DB") else {
            return fail("metrics configuration is invalid");
        };
        match require_metrics_db(&PathBuf::from(db_raw), &ui_dir) {
            Ok(db_path) => Some(MetricsConfig { db_path }),
            Err(e) => return fail(&e),
        }
    } else {
        None
    };

    let config = ChatConfig {
        port,
        ui_dir,
        scratch_root,
        provider,
        turn_timeout: Duration::from_secs(timeout_secs),
        conversation_ttl: Duration::from_secs(CONVERSATION_TTL_SECS),
        obs_enabled,
        obs_capture_level,
        metrics,
    };
    let state = ServiceState::new(config.clone());
    if obs_enabled && state.observability().is_none() {
        return fail("observability could not be initialised");
    }
    if let Some(metrics_config) = &config.metrics {
        let boot_id = state
            .observability()
            .map(|obs| obs.boot_id().to_owned())
            .unwrap_or_default();
        // Connect + migrate on a short-lived runtime before serving; the
        // pool's worker threads outlive it (verified by the reopen test).
        // Any failure is a startup refusal, never a half-enabled route.
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(_) => return fail("metrics database could not be opened"),
        };
        let opened = runtime.block_on(vaelstan_server::metrics::MetricsStore::open_async(
            metrics_config.db_path.clone(),
            boot_id,
        ));
        match opened {
            Ok(store) => {
                if !state.attach_metrics(store) {
                    return fail("metrics database could not be opened");
                }
            }
            Err(_) => return fail("metrics database could not be opened"),
        }
    }
    vaelstan_server::build_app_builder(config, state).run()
}
