//! The optional `shell-env emit` / `shell-env check` edge, behind the
//! `shell-env` CLI feature.
//!
//! This module owns the conversion from parsed flags to the typed
//! `vaelstan_shell_env` plan and the mapping of outcomes to the CLI
//! exit-code contract (`0` ok, `1` invalid plan, `2` usage or I/O). It
//! never installs anything, edits dotfiles, sources external
//! configuration, or reads the process environment: `emit` prints a
//! script for the user to install by hand, and `check` prints roots,
//! operation kinds, variable names, and entry counts only — never values.
//!
//! Flag grouping (preserved from the reviewed `shell-env` example CLI):
//! `--root <abs-dir>` starts a new root; each following operation flag
//! (`--set`, `--unset`, `--prepend`, `--append`, `--remove`) attaches to
//! the most recent root. Repeated path flags of one kind for a root
//! coalesce into a single operation, preserving flag order; more than one
//! path operation kind per root is rejected by plan validation.

use std::path::PathBuf;

use vaelstan_command::{OptionOccurrenceValue, Parsed};
use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellPlan};

use crate::{help_text_for, print_stdout, sanitize};

/// Handles `shell-env emit`: renders the plan for the required `--shell`.
pub(crate) fn emit(parsed: &Parsed<'_>) -> u8 {
    let (shell, plan) = match plan_from(parsed, true) {
        Ok(plan) => plan,
        Err(code) => return code,
    };
    match plan.render(shell) {
        Ok(script) => print_stdout(&script),
        Err(error) => {
            eprintln!("error: {error}");
            1
        }
    }
}

/// Handles `shell-env check`: validates the plan (including per-shell
/// rendering, so separator problems fail here too) and prints a
/// value-free summary. `--shell` defaults to `bash`; it names the shell
/// the plan is checked for rendering against.
pub(crate) fn check(parsed: &Parsed<'_>) -> u8 {
    let (shell, plan) = match plan_from(parsed, false) {
        Ok(plan) => plan,
        Err(code) => return code,
    };
    let validated = match plan.validate() {
        Ok(validated) => validated,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    if let Err(error) = validated.render(shell) {
        eprintln!("error: {error}");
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

/// Converts the parsed flags to a `(shell, plan)` pair, printing any
/// diagnostic itself. Usage-shaped problems (unknown shell, an operation
/// before any `--root`, a `--set` without `NAME=VALUE`) exit `2`;
/// plan-shaped problems (an invalid or reserved variable name) exit `1`,
/// matching the reviewed example CLI.
fn plan_from(parsed: &Parsed<'_>, shell_required: bool) -> Result<(Shell, ShellPlan), u8> {
    let shell_text = parsed.string("shell");
    let shell = match shell_text {
        Some(text) => match Shell::parse(text) {
            Some(shell) => shell,
            None => {
                return Err(usage_error(
                    parsed,
                    &format!("unknown shell '{}'", sanitize(text)),
                ));
            }
        },
        None if shell_required => {
            // The parser enforces the required option; this is unreachable
            // for emit, but keep the edge total rather than panicking.
            return Err(usage_error(parsed, "missing required option '--shell'"));
        }
        None => Shell::Bash,
    };

    let mut roots: Vec<RootRule> = Vec::new();
    for occurrence in parsed.ordered_options() {
        match (occurrence.name(), occurrence.value()) {
            ("shell", _) => {}
            ("root", OptionOccurrenceValue::Path(path)) => {
                roots.push(RootRule::new(PathBuf::from(path), Vec::new()));
            }
            ("set", OptionOccurrenceValue::Text(value)) => {
                let current = match roots.last_mut() {
                    Some(current) => current,
                    None => return Err(usage_error(parsed, "operation flag before any --root")),
                };
                let Some((name, val)) = value.split_once('=') else {
                    return Err(usage_error(parsed, "--set expects NAME=VALUE"));
                };
                let name = match EnvName::new(name) {
                    Ok(name) => name,
                    Err(error) => {
                        eprintln!("error: {error}");
                        return Err(1);
                    }
                };
                current.ops.push(EnvOp::Set {
                    name,
                    value: val.to_string(),
                });
            }
            ("unset", OptionOccurrenceValue::Text(value)) => {
                let current = match roots.last_mut() {
                    Some(current) => current,
                    None => return Err(usage_error(parsed, "operation flag before any --root")),
                };
                let name = match EnvName::new(value) {
                    Ok(name) => name,
                    Err(error) => {
                        eprintln!("error: {error}");
                        return Err(1);
                    }
                };
                current.ops.push(EnvOp::Unset { name });
            }
            ("prepend", OptionOccurrenceValue::Path(path)) => {
                let current = match roots.last_mut() {
                    Some(current) => current,
                    None => return Err(usage_error(parsed, "operation flag before any --root")),
                };
                push_path_entry(&mut current.ops, PathKind::Prepend, PathBuf::from(path));
            }
            ("append", OptionOccurrenceValue::Path(path)) => {
                let current = match roots.last_mut() {
                    Some(current) => current,
                    None => return Err(usage_error(parsed, "operation flag before any --root")),
                };
                push_path_entry(&mut current.ops, PathKind::Append, PathBuf::from(path));
            }
            ("remove", OptionOccurrenceValue::Path(path)) => {
                let current = match roots.last_mut() {
                    Some(current) => current,
                    None => return Err(usage_error(parsed, "operation flag before any --root")),
                };
                push_path_entry(&mut current.ops, PathKind::Remove, PathBuf::from(path));
            }
            // The static spec declares no other options on these leaves,
            // and the parser has already rejected everything else.
            _ => return Err(usage_error(parsed, "unexpected argument")),
        }
    }
    Ok((shell, ShellPlan::new(roots)))
}

#[derive(Clone, Copy)]
enum PathKind {
    Prepend,
    Append,
    Remove,
}

/// Repeated path flags for one root coalesce into a single operation (the
/// library allows one path operation per root per kind grouping), preserving
/// flag order.
fn push_path_entry(ops: &mut Vec<EnvOp>, kind: PathKind, entry: PathBuf) {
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

/// Prints `error: <message>` plus the matched leaf's help to stderr and
/// returns the usage exit code. The message must already be sanitized.
fn usage_error(parsed: &Parsed<'_>, message: &str) -> u8 {
    eprintln!("error: {message}");
    eprint!("{}", help_text_for(parsed.path()));
    2
}
