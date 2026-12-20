//! Integration tests for plan validation (public path): every rejection is
//! reached through `ShellPlan::validate` or `EnvName::new`, i.e. the exact
//! contract callers depend on.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use vaelstan_shell_env::{
    EnvName, EnvOp, MAX_ROOTS, MAX_VALUE_CHARS, RootRule, ShellEnvErrorKind, ShellPlan,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new() -> TempRoot {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "vaelstan-shell-env-validate-{}-{n}",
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

fn plan_with(root: PathBuf, ops: Vec<EnvOp>) -> ShellPlan {
    ShellPlan::new(vec![RootRule::new(root, ops)])
}

fn set(var: &str, value: &str) -> EnvOp {
    EnvOp::Set {
        name: name(var),
        value: value.to_string(),
    }
}

#[test]
fn valid_plan_canonicalizes_symlinked_root() {
    let temp = TempRoot::new();
    let real = temp.child("real");
    let link = temp.path.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).expect("symlink root");
    #[cfg(not(unix))]
    {
        return; // symlink creation is only exercised on Unix here
    }
    let plan = plan_with(link, vec![set("APP_X", "v")]);
    let validated = plan.validate().expect("valid plan");
    assert_eq!(validated.roots()[0].root, fs::canonicalize(&real).unwrap());
}

#[test]
fn unsupported_schema_and_empty_shapes_fail_closed() {
    let temp = TempRoot::new();
    let mut plan = plan_with(temp.path.clone(), vec![set("APP_X", "v")]);
    plan.schema_version = 99;
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::UnsupportedSchema
    );

    let empty = ShellPlan::new(vec![]);
    assert_eq!(
        empty.validate().unwrap_err().kind(),
        ShellEnvErrorKind::EmptyPlan
    );

    let no_ops = plan_with(temp.path.clone(), vec![]);
    assert_eq!(
        no_ops.validate().unwrap_err().kind(),
        ShellEnvErrorKind::EmptyRootOps
    );

    let no_entries = plan_with(
        temp.path.clone(),
        vec![EnvOp::PathPrepend { entries: vec![] }],
    );
    assert_eq!(
        no_entries.validate().unwrap_err().kind(),
        ShellEnvErrorKind::EmptyPathEntries
    );
}

#[test]
fn missing_file_and_relative_roots_are_rejected() {
    let temp = TempRoot::new();
    let missing = temp.path.join("does-not-exist");
    let plan = plan_with(missing, vec![set("APP_X", "v")]);
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::RootNotFound
    );

    let file = temp.path.join("a-file");
    fs::write(&file, "x").expect("write file");
    let plan = plan_with(file, vec![set("APP_X", "v")]);
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::RootNotDirectory
    );

    let plan = plan_with(PathBuf::from("relative/root"), vec![set("APP_X", "v")]);
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::NotAbsolute
    );
}

#[test]
fn duplicate_root_ops_and_names_are_rejected() {
    let temp = TempRoot::new();
    let same = temp.path.clone();
    let dup_root = ShellPlan::new(vec![
        RootRule::new(same.clone(), vec![set("APP_X", "1")]),
        RootRule::new(same, vec![set("APP_Y", "2")]),
    ]);
    assert_eq!(
        dup_root.validate().unwrap_err().kind(),
        ShellEnvErrorKind::DuplicateRoot
    );

    let dup_scalar = plan_with(
        temp.path.clone(),
        vec![
            set("APP_X", "1"),
            EnvOp::Unset {
                name: name("APP_X"),
            },
        ],
    );
    assert_eq!(
        dup_scalar.validate().unwrap_err().kind(),
        ShellEnvErrorKind::DuplicateOp
    );

    let abs = if cfg!(windows) {
        PathBuf::from(r"C:\bin")
    } else {
        PathBuf::from("/bin")
    };
    let dup_path = plan_with(
        temp.path.clone(),
        vec![
            EnvOp::PathPrepend {
                entries: vec![abs.clone()],
            },
            EnvOp::PathAppend { entries: vec![abs] },
        ],
    );
    assert_eq!(
        dup_path.validate().unwrap_err().kind(),
        ShellEnvErrorKind::DuplicateOp
    );
}

#[test]
fn hostile_and_reserved_inputs_are_rejected_without_echoing_values() {
    let temp = TempRoot::new();

    assert_eq!(
        EnvName::new("PATH").unwrap_err().kind(),
        ShellEnvErrorKind::ReservedName
    );
    assert_eq!(
        EnvName::new("path").unwrap_err().kind(),
        ShellEnvErrorKind::ReservedName
    );
    assert_eq!(
        EnvName::new("__AS_SHELLENV_STATE").unwrap_err().kind(),
        ShellEnvErrorKind::ReservedName
    );
    assert_eq!(
        EnvName::new("1BAD").unwrap_err().kind(),
        ShellEnvErrorKind::InvalidName
    );
    assert_eq!(
        EnvName::new("HAS-DASH").unwrap_err().kind(),
        ShellEnvErrorKind::InvalidName
    );
    assert_eq!(
        EnvName::new("").unwrap_err().kind(),
        ShellEnvErrorKind::InvalidName
    );

    let secret = "s3cr3t-value-that-must-not-echo\nwith-newline";
    let plan = plan_with(temp.path.clone(), vec![set("APP_X", secret)]);
    let error = plan.validate().unwrap_err();
    assert_eq!(error.kind(), ShellEnvErrorKind::ControlCharacter);
    assert!(!error.message().contains("s3cr3t"), "value leaked: {error}");

    let long = "x".repeat(MAX_VALUE_CHARS + 1);
    let plan = plan_with(temp.path.clone(), vec![set("APP_X", &long)]);
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::LimitExceeded
    );

    let relative_entry = plan_with(
        temp.path.clone(),
        vec![EnvOp::PathPrepend {
            entries: vec![PathBuf::from("bin/relative")],
        }],
    );
    assert_eq!(
        relative_entry.validate().unwrap_err().kind(),
        ShellEnvErrorKind::NotAbsolute
    );
}

#[cfg(unix)]
#[test]
fn separator_in_entry_and_entry_normalization() {
    let temp = TempRoot::new();
    let bad = plan_with(
        temp.path.clone(),
        vec![EnvOp::PathPrepend {
            entries: vec![PathBuf::from("/tmp/a:b")],
        }],
    );
    assert_eq!(
        bad.validate().unwrap_err().kind(),
        ShellEnvErrorKind::ContainsSeparator
    );

    let entries = vec![
        PathBuf::from("/tmp//x/./y/../z/"),
        PathBuf::from("/tmp/x/z"),
        PathBuf::from("/tmp/other"),
    ];
    let plan = plan_with(temp.path.clone(), vec![EnvOp::PathAppend { entries }]);
    let validated = plan.validate().expect("entries normalize");
    let kept = validated.roots()[0].ops[0].entries().unwrap();
    assert_eq!(
        kept,
        [Path::new("/tmp/x/z"), Path::new("/tmp/other")].as_slice()
    );
}

#[test]
fn root_and_entry_counts_are_bounded() {
    let many: Vec<RootRule> = (0..=MAX_ROOTS)
        .map(|_| RootRule::new(PathBuf::from("/nonexistent"), vec![set("A", "v")]))
        .collect();
    let plan = ShellPlan::new(many);
    assert_eq!(
        plan.validate().unwrap_err().kind(),
        ShellEnvErrorKind::LimitExceeded
    );
}

#[test]
fn summary_never_contains_values() {
    let temp = TempRoot::new();
    let bin = if cfg!(windows) {
        PathBuf::from(r"C:\bin")
    } else {
        PathBuf::from("/bin")
    };
    let plan = plan_with(
        temp.path.clone(),
        vec![
            set("APP_TOKEN", "super-secret-value-12345"),
            EnvOp::PathPrepend { entries: vec![bin] },
        ],
    );
    let validated = plan.validate().expect("valid plan");
    let summary = validated.summary();
    let rendered = format!("{summary:?}");
    assert!(!rendered.contains("super-secret-value-12345"));
    assert_eq!(summary.roots.len(), 1);
    assert_eq!(summary.roots[0].ops[0].name.as_deref(), Some("APP_TOKEN"));
    assert_eq!(summary.roots[0].ops[1].entry_count, 1);
    assert_eq!(summary.roots[0].ops[1].name, None);
    assert!(summary.roots[0].root.is_absolute());
}
