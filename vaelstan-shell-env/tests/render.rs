//! Integration tests for script generation (public path), behind the
//! `generate` feature. These assert on rendered bytes a consumer depends
//! on: determinism, per-shell registration hooks, inert hostile literals,
//! and the per-shell separator refusal.

#![cfg(feature = "generate")]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellEnvErrorKind, ShellPlan};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new() -> TempRoot {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "vaelstan-shell-env-render-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp root");
        TempRoot { path }
    }

    fn child(&self, name: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::create_dir_all(&path).expect("create child dir");
        path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn name(value: &str) -> EnvName {
    EnvName::new(value).expect("test name is valid")
}

const HOSTILE: &str = "a'b\"c\\d$(HOME)`echo x`;&&* -n";

fn fixture() -> (TempRoot, ShellPlan) {
    let temp = TempRoot::new();
    let outer = temp.child("outer");
    let inner = temp.child("outer/inner");
    let bin = if cfg!(windows) {
        PathBuf::from(r"C:\bin")
    } else {
        PathBuf::from("/bin")
    };
    // Inner listed first on purpose: rendering must order by depth.
    let plan = ShellPlan::new(vec![
        RootRule::new(
            inner,
            vec![EnvOp::Set {
                name: name("APP_X"),
                value: "inner".to_string(),
            }],
        ),
        RootRule::new(
            outer,
            vec![
                EnvOp::Set {
                    name: name("APP_X"),
                    value: HOSTILE.to_string(),
                },
                EnvOp::Set {
                    name: name("APP_EMPTY"),
                    value: String::new(),
                },
                EnvOp::Unset {
                    name: name("APP_GONE"),
                },
                EnvOp::PathPrepend { entries: vec![bin] },
            ],
        ),
    ]);
    (temp, plan)
}

#[test]
fn rendering_is_deterministic_and_complete_for_all_shells() {
    let (_temp, plan) = fixture();
    for shell in Shell::ALL {
        let first = plan.render(shell).expect("render");
        let second = plan.render(shell).expect("render again");
        assert_eq!(first, second, "{} must be deterministic", shell.name());
        assert!(first.ends_with('\n'), "{} ends with newline", shell.name());
        assert!(
            first.contains(&format!("for {}. schema_version=1", shell.name())),
            "{} header",
            shell.name()
        );
        assert!(
            !first.contains("eval(") && !first.contains("eval ") && !first.contains("eval\n"),
            "{} must not contain a dynamic execution construct",
            shell.name()
        );
    }
}

#[test]
fn hostile_value_is_inert_quoted_literal_per_shell() {
    let (_temp, plan) = fixture();

    let bash = plan.render(Shell::Bash).unwrap();
    assert!(
        bash.contains("export APP_X='a'\\''b\"c\\d$(HOME)`echo x`;&&* -n'"),
        "bash single-quote form"
    );
    assert!(bash.contains("export APP_EMPTY=''"), "empty stays a value");

    let zsh = plan.render(Shell::Zsh).unwrap();
    assert!(zsh.contains("export APP_X='a'\\''b\"c\\d$(HOME)`echo x`;&&* -n'"));

    let fish = plan.render(Shell::Fish).unwrap();
    assert!(
        fish.contains("set -gx APP_X 'a\\'b\"c\\\\d$(HOME)`echo x`;&&* -n'"),
        "fish escaped form"
    );

    let ps = plan.render(Shell::PowerShell).unwrap();
    assert!(
        ps.contains("$env:APP_X = 'a''b\"c\\d$(HOME)`echo x`;&&* -n'"),
        "powershell doubled-quote form"
    );

    let nu = plan.render(Shell::Nushell).unwrap();
    assert!(
        nu.contains(HOSTILE) && nu.contains("r#'"),
        "nushell raw-string form carries the literal verbatim"
    );
}

#[test]
fn each_shell_registers_its_native_hook_and_cd_entry() {
    let (_temp, plan) = fixture();

    let bash = plan.render(Shell::Bash).unwrap();
    assert!(bash.contains("shellenv-cd()"), "bash cd function");
    assert!(bash.contains("PROMPT_COMMAND"), "bash hook");
    assert!(bash.contains("builtin cd"), "bash cd delegates to builtin");

    let zsh = plan.render(Shell::Zsh).unwrap();
    assert!(zsh.contains("shellenv-cd()"), "zsh cd function");
    assert!(zsh.contains("chpwd_functions"), "zsh chpwd hook");
    assert!(zsh.contains("precmd_functions"), "zsh precmd safety net");

    let fish = plan.render(Shell::Fish).unwrap();
    assert!(fish.contains("function shellenv-cd"), "fish cd function");
    assert!(fish.contains("--on-variable PWD"), "fish hook");
    assert!(fish.contains("set -g "), "fish global state");
    assert!(!fish.contains("fish_add_path"), "no universal-var writes");

    let ps = plan.render(Shell::PowerShell).unwrap();
    assert!(ps.contains("function Invoke-ShellEnvCd"), "ps cd function");
    assert!(ps.contains("function global:prompt"), "ps prompt wrapper");
    assert!(ps.contains("Provider.Name"), "ps filesystem-only guard");
    assert!(ps.contains("-LiteralPath"), "ps literal cd");

    let nu = plan.render(Shell::Nushell).unwrap();
    assert!(nu.contains("def --env shellenv-cd"), "nu cd function");
    assert!(nu.contains("env_change"), "nu hook");
    assert!(nu.contains("hide-env"), "nu unset");
    assert!(nu.contains("r#'"), "nu raw strings");
}

#[test]
fn desired_stack_is_ordered_outermost_first() {
    let temp = TempRoot::new();
    let outer = temp.child("outer");
    let inner = temp.child("outer/inner");
    let plan = ShellPlan::new(vec![
        RootRule::new(
            inner.clone(),
            vec![EnvOp::Set {
                name: name("APP_INNER"),
                value: "1".to_string(),
            }],
        ),
        RootRule::new(
            outer.clone(),
            vec![EnvOp::Set {
                name: name("APP_OUTER"),
                value: "1".to_string(),
            }],
        ),
    ]);
    let bash = plan.render(Shell::Bash).unwrap();
    let outer_pos = bash
        .find(&format!(
            "__as_shellenv_matches \"$__as_cwd\" '{}'",
            outer.display()
        ))
        .expect("outer match check");
    let inner_pos = bash
        .find(&format!(
            "__as_shellenv_matches \"$__as_cwd\" '{}'",
            inner.display()
        ))
        .expect("inner match check");
    assert!(outer_pos < inner_pos, "outermost must be pushed first");
}

#[cfg(unix)]
#[test]
fn powershell_rejects_semicolon_entry_other_shells_accept() {
    let temp = TempRoot::new();
    let plan = ShellPlan::new(vec![RootRule::new(
        temp.path.clone(),
        vec![EnvOp::PathPrepend {
            entries: vec![PathBuf::from("/tmp/a;b")],
        }],
    )]);
    assert!(plan.render(Shell::Bash).is_ok());
    let error = plan.render(Shell::PowerShell).unwrap_err();
    assert_eq!(error.kind(), ShellEnvErrorKind::ContainsSeparator);
}

#[test]
fn invalid_plan_renders_nothing() {
    let plan = ShellPlan::new(vec![RootRule::new(
        PathBuf::from("relative"),
        vec![EnvOp::Set {
            name: name("APP_X"),
            value: "v".to_string(),
        }],
    )]);
    for shell in Shell::ALL {
        assert!(
            plan.render(shell).is_err(),
            "{} must fail closed",
            shell.name()
        );
    }
}
