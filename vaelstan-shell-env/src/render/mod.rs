//! Script rendering behind the `generate` feature.
//!
//! Every literal interpolated into a script (roots, names, values, path
//! entries) passes through the per-shell escaper for that shell, even
//! though validation already rejected control characters: quoting is
//! defence in depth, and the escapers are safe for arbitrary strings.

mod fish;
mod nushell;
mod posix;
mod powershell;

use crate::{Shell, ShellEnvError, ShellEnvErrorKind, ValidatedPlan};

/// Renders the validated plan for `shell`, after the per-shell separator
/// check that validation (host-oriented) cannot perform.
pub(crate) fn render_validated(
    plan: &ValidatedPlan,
    shell: Shell,
) -> Result<String, ShellEnvError> {
    check_shell_separators(plan, shell)?;
    Ok(match shell {
        Shell::Bash | Shell::Zsh => posix::render(plan, shell),
        Shell::Fish => fish::render(plan),
        Shell::PowerShell => powershell::render(plan),
        Shell::Nushell => nushell::render(plan),
    })
}

/// The path-list separator `shell` uses on this host: `;` for PowerShell,
/// the host separator for Nushell, `:` for the POSIX shells and fish.
fn shell_path_separator(shell: Shell) -> char {
    match shell {
        Shell::PowerShell => ';',
        Shell::Nushell if std::path::MAIN_SEPARATOR == '\\' => ';',
        _ => ':',
    }
}

fn check_shell_separators(plan: &ValidatedPlan, shell: Shell) -> Result<(), ShellEnvError> {
    let separator = shell_path_separator(shell);
    for root in plan.roots() {
        for op in &root.ops {
            if let Some(entries) = op.entries() {
                for entry in entries {
                    if let Some(text) = entry.to_str()
                        && text.contains(separator)
                    {
                        return Err(ShellEnvError::new(
                            ShellEnvErrorKind::ContainsSeparator,
                            format!(
                                "path entry '{}' contains the {} path-list separator '{separator}'",
                                super::sanitize_token(text),
                                shell.name()
                            ),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Root indices in desired-stack order: shallowest (outermost) first, then
/// definition order. Matching roots always form a containment chain, so
/// this ordering is the frame-stack order reconciliation maintains.
pub(crate) fn ordered_root_indices(plan: &ValidatedPlan) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..plan.roots().len()).collect();
    indices.sort_by_key(|&i| (plan.roots()[i].root.components().count(), i));
    indices
}

pub(crate) fn header(shell: Shell) -> String {
    format!(
        "# vaelstan-shell-env generated integration for {}. schema_version={}.\n\
         # Opt-in: install/source this file yourself (see the crate README). Sourcing twice is safe.\n\
         # All interpolated values are quoted literals; this file runs no dynamic execution\n\
         # and calls back into no generator binary at runtime.\n",
        shell.name(),
        crate::SCHEMA_VERSION
    )
}

// Category: private-helper escape (exact output). Values are validated
// (no control characters) before rendering; this is defence in depth, and
// the helper is exercised directly with hostile inputs in tests.
fn bash_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

// Category: private-helper escape (exact output).
fn fish_single_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

// Category: private-helper escape (exact output).
fn powershell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Nushell raw string literal: `r#'...'#` with enough `#` characters that
/// the terminator cannot occur in `value`. Raw strings interpret no
/// escapes; control characters (including newlines) are rejected by
/// validation before this runs, so the literal is always single-line-safe.
fn nushell_raw_string(value: &str) -> String {
    let mut hashes = String::from("#");
    while value.contains(&format!("'{hashes}")) {
        hashes.push('#');
    }
    format!("r{hashes}'{value}'{hashes}")
}

#[cfg(test)]
mod tests {
    use super::{
        bash_single_quote, fish_single_quote, nushell_raw_string, powershell_single_quote,
    };

    // Category: private-helper escape (exact output).
    #[test]
    fn bash_single_quote_escapes() {
        assert_eq!(bash_single_quote("plain"), "'plain'");
        assert_eq!(bash_single_quote("a'b"), "'a'\\''b'");
        assert_eq!(bash_single_quote("$(rm) `x` ;y"), "'$(rm) `x` ;y'");
        assert_eq!(bash_single_quote(""), "''");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn fish_single_quote_escapes() {
        assert_eq!(fish_single_quote("plain"), "'plain'");
        assert_eq!(fish_single_quote("a'b"), "'a\\'b'");
        assert_eq!(fish_single_quote("a\\b"), "'a\\\\b'");
        assert_eq!(fish_single_quote("$(x)"), "'$(x)'");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn powershell_single_quote_escapes() {
        assert_eq!(powershell_single_quote("plain"), "'plain'");
        assert_eq!(powershell_single_quote("a'b"), "'a''b'");
        assert_eq!(powershell_single_quote("$(x)"), "'$(x)'");
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn nushell_raw_string_escapes() {
        assert_eq!(nushell_raw_string("plain"), "r#'plain'#");
        assert_eq!(nushell_raw_string("a'b"), "r#'a'b'#");
        assert_eq!(nushell_raw_string("a'#b"), "r##'a'#b'##");
        assert_eq!(nushell_raw_string("a'##b"), "r###'a'##b'###");
        assert_eq!(nushell_raw_string("$x \"q\" \\"), "r#'$x \"q\" \\'#");
        assert_eq!(nushell_raw_string(""), "r#''#");
    }
}
