//! Integration tests for the feature-gated `shell-env emit` / `check`
//! commands. This file compiles to an empty suite without the `shell-env`
//! feature, which is the zero-cost-disabled evidence for the default build.

#![cfg(feature = "shell-env")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vaelstan"))
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

fn temp_tree(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vaelstan-cli-shell-env-test-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("root/sub")).expect("create outer root");
    fs::create_dir_all(dir.join("root/bin")).expect("create bin dir");
    dir
}

#[test]
fn check_groups_operations_under_the_most_recent_root() {
    let dir = temp_tree("groups");
    let outer = dir.join("root");
    let inner = dir.join("root/sub");
    let bin = dir.join("root/bin");
    let output = run(
        &[
            "shell-env",
            "check",
            "--shell",
            "bash",
            "--root",
            &outer.to_string_lossy(),
            "--set",
            "APP_X=outer-value",
            "--prepend",
            &bin.to_string_lossy(),
            "--root",
            &inner.to_string_lossy(),
            "--unset",
            "APP_X",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    assert!(
        text.starts_with("ok shell=bash schema_version=1 roots=2\n"),
        "{text}"
    );
    assert!(text.contains("  set APP_X\n"), "{text}");
    assert!(text.contains("  path-prepend entries=1\n"), "{text}");
    assert!(text.contains("  unset APP_X\n"), "{text}");
    // The canonical root spelling is reported, never a supplied value.
    assert!(!text.contains("outer-value"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_never_prints_values() {
    let dir = temp_tree("novalues");
    let outer = dir.join("root");
    let output = run(
        &[
            "shell-env",
            "check",
            "--root",
            &outer.to_string_lossy(),
            "--set",
            "APP_TOKEN=sentinel-value-must-not-print",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(!text.contains("sentinel-value-must-not-print"), "{text}");
    assert!(text.contains("set APP_TOKEN"), "{text}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn emit_prints_the_opt_in_script_and_nothing_else() {
    let dir = temp_tree("emit");
    let outer = dir.join("root");
    let bin = dir.join("root/bin");
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--root",
            &outer.to_string_lossy(),
            "--set",
            "APP_X=hello",
            "--prepend",
            &bin.to_string_lossy(),
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let script = stdout(&output);
    assert!(
        script.contains("vaelstan-shell-env generated integration"),
        "{script}"
    );
    assert!(script.contains("APP_X"), "{script}");
    assert!(!script.contains("eval"), "no dynamic execution: {script}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_plans_are_exit_1_and_usage_shapes_exit_2() {
    let dir = temp_tree("invalid");
    let outer = dir.join("root");
    let outer_text = outer.to_string_lossy();

    // Relative root: plan-invalid, fail closed.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--root",
            "relative/dir",
            "--set",
            "APP_X=v",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("not_absolute"),
        "{}",
        stderr(&output)
    );

    // Missing root directory: plan-invalid.
    let missing = dir.join("nope");
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--root",
            &missing.to_string_lossy(),
            "--set",
            "APP_X=v",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("root_not_found"),
        "{}",
        stderr(&output)
    );

    // Reserved scalar name: plan-invalid.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--root",
            &outer_text,
            "--set",
            "PATH=/x",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("reserved_name"),
        "{}",
        stderr(&output)
    );

    // Unknown shell: usage.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "tcsh",
            "--root",
            &outer_text,
            "--set",
            "APP_X=v",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("unknown shell"),
        "{}",
        stderr(&output)
    );

    // Operation before any --root: usage.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--set",
            "APP_X=v",
            "--root",
            &outer_text,
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("before any --root"),
        "{}",
        stderr(&output)
    );

    // --set without NAME=VALUE: usage.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--shell",
            "bash",
            "--root",
            &outer_text,
            "--set",
            "APP_X",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("NAME=VALUE"),
        "{}",
        stderr(&output)
    );

    // Missing required --shell for emit: parser usage error.
    let output = run(
        &[
            "shell-env",
            "emit",
            "--root",
            &outer_text,
            "--set",
            "APP_X=v",
        ],
        &dir,
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");

    // Nested help is available on the feature-gated branch too.
    let output = run(&["shell-env", "emit", "--help"], &dir);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("Usage:"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shell_env_completions_only_appear_with_the_feature() {
    let dir = temp_tree("completions");
    let output = run(&["completions", "bash"], &dir);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains("shell-env emit"),
        "feature build completes its own shell-env commands"
    );
    let _ = fs::remove_dir_all(&dir);
}
