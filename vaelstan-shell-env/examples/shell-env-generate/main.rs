//! `shell-env-generate`: example CLI that renders opt-in shell integrations
//! from repeatable flags, or checks a plan without printing any values.
//!
//! This example is the edge of the crate: it owns `env::args_os`, output,
//! and exit codes (0 ok, 1 invalid plan, 2 usage or I/O). It never reads
//! repository configuration, never edits a shell dotfile, and never
//! installs anything: `emit` prints the script to stdout for the user to
//! install by hand, and `check` prints names and entry counts only.
//!
//! Flag grouping: `--root <abs>` starts a new root; each following
//! operation flag (`--set`, `--unset`, `--prepend`, `--append`,
//! `--remove`) attaches to the most recent root. `--shell` is required
//! exactly once for `emit` and optional for `check` (default `bash`).

use std::env;
use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellPlan};

const USAGE: &str = "\
Usage:
  shell-env-generate emit --shell <bash|zsh|fish|powershell|nushell|nu>
      --root <abs-dir> [--set NAME=VALUE | --unset NAME |
                        --prepend <abs-dir> | --append <abs-dir> |
                        --remove <abs-dir>]...
      [--root <abs-dir> ...]
  shell-env-generate check [--shell <shell>] --root <abs-dir> [ops...]

emit prints the opt-in integration script for the shell to stdout.
check validates and prints roots, operation kinds, variable names, and
entry counts (never values) to stdout.
Exit codes: 0 ok, 1 invalid plan, 2 usage or I/O.
";

fn main() -> ExitCode {
    ExitCode::from(run(env::args_os().skip(1).collect()))
}

struct PlanArgs {
    shell: Option<Shell>,
    roots: Vec<RootRule>,
}

enum Parsed {
    Run(PlanArgs),
    /// Exit code to return (help text already handled by caller).
    Exit(u8),
}

fn run(args: Vec<OsString>) -> u8 {
    let mut iter = args.iter();
    let Some(command) = iter.next() else {
        eprint!("error: missing command\n{USAGE}");
        return 2;
    };
    let rest: Vec<&OsString> = iter.collect();
    match command.to_str() {
        Some("emit") => emit(&rest),
        Some("check") => check(&rest),
        Some("-h") | Some("--help") | Some("help") => {
            print_stdout(USAGE);
            0
        }
        _ => {
            eprint!("error: unknown command\n{USAGE}");
            2
        }
    }
}

fn emit(args: &[&OsString]) -> u8 {
    let (plan_args, shell) = match parse_plan_args(args, true) {
        Ok(Parsed::Run(plan_args)) => {
            let shell = plan_args.shell.expect("emit requires --shell");
            (plan_args, shell)
        }
        Ok(Parsed::Exit(code)) => return code,
        Err(code) => return code,
    };
    let plan = ShellPlan::new(plan_args.roots);
    match plan.render(shell) {
        Ok(script) => print_stdout(&script),
        Err(error) => {
            eprintln!("error: {}: {}", error.kind().as_str(), error.message());
            1
        }
    }
}

fn check(args: &[&OsString]) -> u8 {
    let plan_args = match parse_plan_args(args, false) {
        Ok(Parsed::Run(plan_args)) => plan_args,
        Ok(Parsed::Exit(code)) => return code,
        Err(code) => return code,
    };
    let shell = plan_args.shell.unwrap_or(Shell::Bash);
    let plan = ShellPlan::new(plan_args.roots);
    let validated = match plan.validate() {
        Ok(validated) => validated,
        Err(error) => {
            eprintln!("error: {}: {}", error.kind().as_str(), error.message());
            return 1;
        }
    };
    if let Err(error) = validated.render(shell) {
        eprintln!("error: {}: {}", error.kind().as_str(), error.message());
        return 1;
    }
    let summary = validated.summary();
    let mut out = String::new();
    out.push_str(&format!(
        "ok shell={} schema_version={} roots={}\n",
        shell.name(),
        summary.schema_version,
        summary.roots.len()
    ));
    for root in &summary.roots {
        out.push_str(&format!("root {}\n", root.root.display()));
        for op in &root.ops {
            match op.name.as_deref() {
                Some(name) => out.push_str(&format!("  {} {}\n", op.kind.as_str(), name)),
                None => out.push_str(&format!(
                    "  {} entries={}\n",
                    op.kind.as_str(),
                    op.entry_count
                )),
            }
        }
    }
    print_stdout(&out)
}

fn usage_error(message: &str) -> u8 {
    eprintln!("error: {message}");
    eprint!("{USAGE}");
    2
}

fn parse_plan_args(args: &[&OsString], shell_required: bool) -> Result<Parsed, u8> {
    let mut shell: Option<Shell> = None;
    let mut roots: Vec<RootRule> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].to_str().unwrap_or_default();
        if flag == "-h" || flag == "--help" {
            print_stdout(USAGE);
            return Ok(Parsed::Exit(0));
        }
        let value_of = |i: &mut usize| -> Result<String, u8> {
            let Some(value) = args.get(*i + 1) else {
                return Err(usage_error("missing value for flag"));
            };
            *i += 1;
            value.to_str().map_or_else(
                || Err(usage_error("flag value is not valid UTF-8")),
                |s| Ok(s.to_string()),
            )
        };
        match flag {
            "--shell" => {
                if shell.is_some() {
                    return Err(usage_error("--shell given more than once"));
                }
                let value = value_of(&mut i)?;
                let Some(parsed) = Shell::parse(&value) else {
                    return Err(usage_error(&format!("unknown shell '{value}'")));
                };
                shell = Some(parsed);
            }
            "--root" => {
                let value = value_of(&mut i)?;
                roots.push(RootRule::new(PathBuf::from(value), Vec::new()));
            }
            "--set" | "--unset" | "--prepend" | "--append" | "--remove" => {
                if roots.is_empty() {
                    return Err(usage_error("operation flag before any --root"));
                }
                let value = value_of(&mut i)?;
                let current = roots.last_mut().expect("checked non-empty");
                match flag {
                    "--set" => {
                        let Some((name, val)) = value.split_once('=') else {
                            return Err(usage_error("--set expects NAME=VALUE"));
                        };
                        let name = match EnvName::new(name) {
                            Ok(name) => name,
                            Err(error) => {
                                eprintln!("error: {}: {}", error.kind().as_str(), error.message());
                                return Err(1);
                            }
                        };
                        current.ops.push(EnvOp::Set {
                            name,
                            value: val.to_string(),
                        });
                    }
                    "--unset" => match EnvName::new(&value) {
                        Ok(name) => current.ops.push(EnvOp::Unset { name }),
                        Err(error) => {
                            eprintln!("error: {}: {}", error.kind().as_str(), error.message());
                            return Err(1);
                        }
                    },
                    "--prepend" => push_path_entry(&mut current.ops, PathKind::Prepend, value),
                    "--append" => push_path_entry(&mut current.ops, PathKind::Append, value),
                    _ => push_path_entry(&mut current.ops, PathKind::Remove, value),
                }
            }
            _ => return Err(usage_error(&format!("unknown argument '{flag}'"))),
        }
        i += 1;
    }
    if shell_required && shell.is_none() {
        return Err(usage_error("--shell is required"));
    }
    if roots.is_empty() {
        return Err(usage_error("at least one --root is required"));
    }
    Ok(Parsed::Run(PlanArgs { shell, roots }))
}

#[derive(Clone, Copy)]
enum PathKind {
    Prepend,
    Append,
    Remove,
}

/// Repeated path flags for one root coalesce into a single operation (the
/// library allows one path operation per root), preserving flag order.
fn push_path_entry(ops: &mut Vec<EnvOp>, kind: PathKind, value: String) {
    let entry = PathBuf::from(value);
    for op in ops.iter_mut() {
        let entries = match (op, kind) {
            (EnvOp::PathPrepend { entries }, PathKind::Prepend)
            | (EnvOp::PathAppend { entries }, PathKind::Append)
            | (EnvOp::PathRemove { entries }, PathKind::Remove) => Some(entries),
            _ => None,
        };
        if let Some(entries) = entries {
            entries.push(entry);
            return;
        }
    }
    ops.push(match kind {
        PathKind::Prepend => EnvOp::PathPrepend {
            entries: vec![entry],
        },
        PathKind::Append => EnvOp::PathAppend {
            entries: vec![entry],
        },
        PathKind::Remove => EnvOp::PathRemove {
            entries: vec![entry],
        },
    });
}

fn print_stdout(text: &str) -> u8 {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    match lock.write_all(text.as_bytes()).and_then(|()| lock.flush()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("error: cannot write to stdout: {error}");
            2
        }
    }
}
