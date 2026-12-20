//! Live-shell integration tests (public path) for bash and zsh, run only
//! when the shell binary is present on the host. Each run is isolated:
//! `env_clear` with only test variables, `HOME` inside a fresh temp tree,
//! no profile/rc files, no network. The driver exercises the explicit
//! `shellenv-cd` entry plus direct reconciliation; hook firing before a
//! prompt is exercised interactively by `eng/smoke.vts`.

#![cfg(feature = "generate")]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellPlan};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempTree {
    path: PathBuf,
}

impl TempTree {
    fn new(tag: &str) -> TempTree {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "vaelstan-shell-env-live-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp tree");
        TempTree { path }
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.path.join(rel);
        fs::create_dir_all(&path).expect("create dir");
        path
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn name(value: &str) -> EnvName {
    EnvName::new(value).expect("test name is valid")
}

fn set(var: &str, value: &str) -> EnvOp {
    EnvOp::Set {
        name: name(var),
        value: value.to_string(),
    }
}

fn shell_present(binary: &str) -> bool {
    Command::new(binary)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn quote_posix(value: &std::path::Path) -> String {
    format!("'{}'", value.to_string_lossy().replace('\'', "'\\''"))
}

fn mark_line(label: &str) -> String {
    format!(
        "printf 'MARK {label} X=<%s> EMPTY=[%s|%s] GONE=[%s|%s] SIB=[%s|%s] PATH=<%s>\\n' \
         \"${{APP_X-UNSET}}\" \"${{APP_EMPTY+x}}\" \"${{APP_EMPTY-UNSET}}\" \
         \"${{APP_GONE+x}}\" \"${{APP_GONE-UNSET}}\" \"${{APP_SIB+x}}\" \"${{APP_SIB-UNSET}}\" \"$PATH\"\n"
    )
}

fn run_driver(
    shell: Shell,
    binary: &str,
    tree: &TempTree,
    hook: &std::path::Path,
    driver: &str,
    extra_env: &[(&str, String)],
) -> String {
    let driver_path = tree.path.join(format!("driver-{b}", b = binary));
    fs::write(&driver_path, driver).expect("write driver");
    let mut command = Command::new(binary);
    match shell {
        Shell::Bash => {
            command.args(["--noprofile", "--norc"]);
        }
        Shell::Zsh => {
            command.arg("-f");
        }
        _ => unreachable!("live driver only supports bash/zsh"),
    }
    command.arg(&driver_path);
    command.env_clear();
    command.env("HOME", &tree.path);
    command.env("ZDOTDIR", &tree.path);
    command.env("TERM", "dumb");
    for (key, value) in extra_env {
        command.env(key, value);
    }
    let output = command.output().expect("run shell driver");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "{binary} driver failed: status={} stdout={stdout} stderr={stderr}",
        output.status
    );
    let _ = hook;
    stdout
}

fn build_plan(tree: &TempTree) -> (ShellPlan, PathBuf, PathBuf, String) {
    let outer = tree.dir("outer");
    let inner = tree.dir("outer/inner");
    let sib1 = tree.dir("outer/sib1");
    let sib2 = tree.dir("outer/sib2");
    let bin1 = tree.dir("bin1");
    let bin2 = tree.dir("bin2");
    let original_path = format!("{}/:/usr/bin:/bin", bin1.display());
    let plan = ShellPlan::new(vec![
        RootRule::new(
            outer.clone(),
            vec![
                set("APP_X", "outer"),
                set("APP_EMPTY", ""),
                EnvOp::Unset {
                    name: name("APP_GONE"),
                },
                EnvOp::PathPrepend {
                    entries: vec![bin1.clone(), bin2],
                },
            ],
        ),
        RootRule::new(inner, vec![set("APP_X", "inner")]),
        RootRule::new(sib1, vec![set("APP_SIB", "one")]),
        RootRule::new(sib2, vec![set("APP_SIB", "two")]),
    ]);
    (plan, outer, bin1, original_path)
}

fn scenario(shell: Shell, binary: &str) {
    if !shell_present(binary) {
        eprintln!("SKIP {binary} live scenario: binary not present");
        return;
    }
    let tree = TempTree::new(binary);
    let (plan, outer, bin1, original_path) = build_plan(&tree);
    let script = plan.render(shell).expect("render script");
    let hook = tree.path.join(format!("hook-{binary}.sh"));
    fs::write(&hook, &script).expect("write hook");

    let mut driver = String::new();
    driver.push_str(&format!("source {}\n", quote_posix(&hook)));
    driver.push_str(&format!("source {}\n", quote_posix(&hook))); // twice: idempotent
    driver.push_str(&mark_line("0-outside"));
    driver.push_str(&format!("shellenv-cd {}\n", quote_posix(&outer)));
    driver.push_str(&mark_line("1-outer"));
    driver.push_str("shellenv-cd inner\n");
    driver.push_str(&mark_line("2-inner"));
    driver.push_str("shellenv-cd ../sib1\n");
    driver.push_str(&mark_line("3-sib1"));
    driver.push_str("shellenv-cd ../sib2\n");
    driver.push_str(&mark_line("4-sib2"));
    driver.push_str("export APP_X=manual\n__as_shellenv_reconcile\n");
    driver.push_str(&mark_line("5-manual"));
    driver.push_str("shellenv-cd /nonexistent-as-shellenv-dir || printf 'MARK cd-failed\\n'\n");
    driver.push_str(&mark_line("6-after-failed-cd"));
    driver.push_str("__as_shellenv_reconcile\n__as_shellenv_reconcile\n");
    driver.push_str(&mark_line("6b-repeated-hook"));
    driver.push_str("shellenv-cd ../..\n");
    driver.push_str(&mark_line("7-out"));
    driver.push_str("printf 'MARKPATH0=<%s>\\n' \"$ORIGINAL_PATH_MARKER\"\n");

    let stdout = run_driver(
        shell,
        binary,
        &tree,
        &hook,
        &driver,
        &[
            ("PATH", original_path.clone()),
            ("APP_X", "preset".to_string()),
            ("APP_GONE", "was-here".to_string()),
            ("ORIGINAL_PATH_MARKER", original_path.clone()),
        ],
    );

    // PATH at mark1: bin2 prepended; bin1 deduped (present with trailing
    // slash) so the original "bin1/" element is kept verbatim, once.
    let expected_path = format!(
        "{}:{}/:/usr/bin:/bin",
        tree.path.join("bin2").display(),
        bin1.display()
    );
    let checks = [
        "MARK 0-outside X=<preset> EMPTY=[|UNSET] GONE=[x|was-here] SIB=[|UNSET]",
        "MARK 1-outer X=<outer> EMPTY=[x|] GONE=[|UNSET] SIB=[|UNSET]",
        "MARK 2-inner X=<inner> EMPTY=[x|] GONE=[|UNSET] SIB=[|UNSET]",
        "MARK 3-sib1 X=<outer> EMPTY=[x|] GONE=[|UNSET] SIB=[x|one]",
        "MARK 4-sib2 X=<outer> EMPTY=[x|] GONE=[|UNSET] SIB=[x|two]",
        "MARK 5-manual X=<manual> EMPTY=[x|] GONE=[|UNSET] SIB=[x|two]",
        "MARK cd-failed",
        "MARK 6-after-failed-cd X=<manual> EMPTY=[x|] GONE=[|UNSET] SIB=[x|two]",
        "MARK 6b-repeated-hook X=<manual> EMPTY=[x|] GONE=[|UNSET] SIB=[x|two]",
        // Leaving the outer root restores preset priors, except APP_X:
        // the user replaced it manually inside, and delta rollback must
        // preserve manual edits rather than snapshot-restoring.
        "MARK 7-out X=<manual> EMPTY=[|UNSET] GONE=[x|was-here] SIB=[|UNSET]",
    ];
    for expected in checks {
        assert!(
            stdout.contains(expected),
            "{binary}: missing `{expected}` in:\n{stdout}"
        );
    }
    assert!(
        stdout.contains("MARK 1-outer") && stdout.contains(&expected_path),
        "{binary}: PATH dedup/order mismatch, expected `{expected_path}` in:\n{stdout}"
    );
    assert!(
        stdout.contains(&format!("MARK 7-out X=<manual> EMPTY=[|UNSET] GONE=[x|was-here] SIB=[|UNSET] PATH=<{original_path}>")),
        "{binary}: PATH not restored verbatim in:\n{stdout}"
    );
}

#[test]
fn bash_live_scenario() {
    scenario(Shell::Bash, "bash");
}

#[test]
fn zsh_live_scenario() {
    scenario(Shell::Zsh, "zsh");
}

fn deleted_cwd_scenario(shell: Shell, binary: &str) {
    if !shell_present(binary) {
        eprintln!("SKIP {binary} deleted-cwd scenario: binary not present");
        return;
    }
    let tree = TempTree::new(&format!("{binary}-deleted"));
    let outer = tree.dir("outer");
    let sub = tree.dir("outer/sub");
    let plan = ShellPlan::new(vec![RootRule::new(
        outer.clone(),
        vec![set("APP_X", "outer")],
    )]);
    let script = plan.render(shell).expect("render script");
    let hook = tree.path.join(format!("hook-{binary}.sh"));
    fs::write(&hook, &script).expect("write hook");
    let mut driver = String::new();
    driver.push_str(&format!("source {}\n", quote_posix(&hook)));
    driver.push_str(&format!("shellenv-cd {}\n", quote_posix(&sub)));
    driver.push_str(&format!("rmdir {}\n", quote_posix(&sub)));
    driver.push_str("__as_shellenv_reconcile\n");
    driver.push_str("printf 'MARK deleted X=<%s>\\n' \"${APP_X-UNSET}\"\n");
    let stdout = run_driver(
        shell,
        binary,
        &tree,
        &hook,
        &driver,
        &[
            ("PATH", "/usr/bin:/bin".to_string()),
            ("APP_X", "preset".to_string()),
        ],
    );
    assert!(
        stdout.contains("MARK deleted X=<preset>"),
        "{binary}: deleted cwd must deactivate, got:\n{stdout}"
    );
}

#[test]
fn bash_deleted_cwd_deactivates() {
    deleted_cwd_scenario(Shell::Bash, "bash");
}

#[test]
fn zsh_deleted_cwd_deactivates() {
    deleted_cwd_scenario(Shell::Zsh, "zsh");
}
