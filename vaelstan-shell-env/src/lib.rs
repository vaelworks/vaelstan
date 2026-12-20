//! Typed, validated shell-environment plans and generated shell integrations.
//!
//! A [`ShellPlan`] is a declarative, versioned allowlist: for each trusted
//! root directory, a fixed set of environment operations ([`EnvOp`]) that a
//! shell applies while the working directory is at or under that root and
//! rolls back when it leaves. This crate only decides and renders; it never
//! prints, logs, reads the process environment, discovers repository
//! configuration, or touches a user's shell. Every effect happens later,
//! inside the user's own shell process, from a generated integration script
//! the user installs by hand (see the crate README for per-shell install
//! instructions and verification status).
//!
//! # Trust model
//!
//! - Roots must be absolute, exist, and be directories at validation time;
//!   they are canonicalized (symlinks resolved) so matching is by physical
//!   directory, component-wise, never by string prefix.
//! - Plans name every variable they touch. Nothing enumerates the
//!   environment, and diagnostics and summaries ([`PlanSummary`]) expose
//!   variable **names** and operation kinds only — never values.
//! - There are no arbitrary commands, hooks, templates, or callbacks. The
//!   five [`EnvOp`] variants are the only effects a plan can express.
//! - Values, names, and paths containing control characters (including
//!   newline and tab) are rejected at validation, before any quoting.
//!
//! # Zero-cost opt-in
//!
//! Rendering ([`ValidatedPlan::render`]) is behind the `generate` feature,
//! which is off by default. A consumer that only validates and summarizes
//! plans links none of the renderers; the `shell-env-generate` example CLI
//! opts in to produce scripts.
//!
//! # Example
//!
//! ```rust
//! use std::path::PathBuf;
//!
//! use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellPlan};
//!
//! let plan = ShellPlan::new(vec![RootRule::new(
//!     PathBuf::from("/tmp"),
//!     vec![EnvOp::Set {
//!         name: EnvName::new("VAELSTAN_DEMO").expect("valid name"),
//!         value: "demo".to_string(),
//!     }],
//! )]);
//! let validated = plan.validate().expect("/tmp exists on every test host");
//! let summary = validated.summary();
//! assert_eq!(summary.roots.len(), 1);
//! assert_eq!(summary.roots[0].ops[0].name.as_deref(), Some("VAELSTAN_DEMO"));
//! # let _ = Shell::Bash; // rendering needs the `generate` feature, see below
//! ```
//!
//! With the `generate` feature enabled, `validated.render(Shell::Bash)`
//! returns the opt-in bash integration script for the same plan.

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "generate")]
mod render;

use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The schema version this crate writes and accepts.
pub const SCHEMA_VERSION: u32 = 1;

/// Maximum number of roots in one plan.
pub const MAX_ROOTS: usize = 64;
/// Maximum number of operations in one root rule.
pub const MAX_OPS_PER_ROOT: usize = 64;
/// Maximum number of entries in one path operation.
pub const MAX_ENTRIES_PER_OP: usize = 64;
/// Maximum length, in characters, of one environment value.
pub const MAX_VALUE_CHARS: usize = 8192;
/// Maximum length, in characters, of one environment variable name.
pub const MAX_NAME_CHARS: usize = 128;
/// Maximum length, in characters, of one root or path-entry string.
pub const MAX_PATH_CHARS: usize = 4096;

/// Variable-name prefix reserved for generated shell state. Plans may not
/// use it (case-insensitively), so generated state can never collide with a
/// planned variable.
const STATE_PREFIX: &str = "__AS_SHELLENV_";

/// Exact variable names (compared case-insensitively) that plans may not
/// touch as scalars: `PATH` changes only through the three path operations,
/// and the rest are shell bookkeeping the hooks themselves rely on.
const RESERVED_NAMES: &[&str] = &[
    "PATH",
    "PWD",
    "OLDPWD",
    "PROMPT_COMMAND",
    "PS1",
    "PS2",
    "PS4",
    "IFS",
    "_",
    "CHPWD_FUNCTIONS",
    "PRECMD_FUNCTIONS",
    "PREEXEC_FUNCTIONS",
];

/// A shell whose integration script can be generated from a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shell {
    /// Bash (`PROMPT_COMMAND` hook).
    Bash,
    /// Zsh (`chpwd_functions` and `precmd_functions` hooks).
    Zsh,
    /// Fish (`--on-variable PWD` function).
    Fish,
    /// PowerShell (`prompt` function wrapper).
    PowerShell,
    /// Nushell (`env_change` hook on `PWD`).
    Nushell,
}

impl Shell {
    /// Every supported shell, in a fixed order.
    pub const ALL: [Shell; 5] = [
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::PowerShell,
        Shell::Nushell,
    ];

    /// Parses a shell name exactly (`"bash"`, `"zsh"`, `"fish"`,
    /// `"powershell"`, or `"nushell"`/`"nu"`). Matching is case-sensitive.
    #[must_use]
    pub fn parse(name: &str) -> Option<Shell> {
        match name {
            "bash" => Some(Shell::Bash),
            "zsh" => Some(Shell::Zsh),
            "fish" => Some(Shell::Fish),
            "powershell" => Some(Shell::PowerShell),
            "nushell" | "nu" => Some(Shell::Nushell),
            _ => None,
        }
    }

    /// The canonical lowercase shell name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::PowerShell => "powershell",
            Shell::Nushell => "nushell",
        }
    }
}

/// A validated environment variable name.
///
/// Construction goes through [`EnvName::new`], which enforces
/// `[A-Za-z_][A-Za-z0-9_]*` plus the reserved-name rules documented on
/// [`ShellEnvErrorKind::ReservedName`], so an `EnvName` value can be
/// interpolated into generated shell code as a bare identifier. Comparison
/// is exact and case-sensitive (POSIX semantics); the reserved check is
/// case-insensitive because PowerShell and Nushell environment keys are.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EnvName(String);

impl EnvName {
    /// Validates `name` and wraps it.
    ///
    /// # Errors
    ///
    /// Returns [`ShellEnvErrorKind::ControlCharacter`] if the name contains
    /// a control character, [`ShellEnvErrorKind::InvalidName`] if it does
    /// not match `[A-Za-z_][A-Za-z0-9_]*` or exceeds
    /// [`MAX_NAME_CHARS`], and [`ShellEnvErrorKind::ReservedName`] for
    /// reserved names and the generated-state prefix.
    pub fn new(name: &str) -> Result<EnvName, ShellEnvError> {
        validate_env_name(name)?;
        Ok(EnvName(name.to_string()))
    }

    /// The validated name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The state of one environment variable recorded by a generated hook before
/// an operation applies: absent, or present with an exact value. Absence is
/// distinguished from present-but-empty; neither is a sentinel string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prior {
    /// The variable was unset.
    Unset,
    /// The variable was set to this exact value (which may be empty).
    Value(String),
}

impl Prior {
    /// Whether this prior records absence.
    #[must_use]
    pub const fn is_unset(&self) -> bool {
        matches!(self, Prior::Unset)
    }
}

/// The kind of one [`EnvOp`], for summaries and diagnostics that must never
/// expose values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpKind {
    /// [`EnvOp::Set`]
    Set,
    /// [`EnvOp::Unset`]
    Unset,
    /// [`EnvOp::PathPrepend`]
    PathPrepend,
    /// [`EnvOp::PathAppend`]
    PathAppend,
    /// [`EnvOp::PathRemove`]
    PathRemove,
}

impl OpKind {
    /// The stable lowercase token for this kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            OpKind::Set => "set",
            OpKind::Unset => "unset",
            OpKind::PathPrepend => "path-prepend",
            OpKind::PathAppend => "path-append",
            OpKind::PathRemove => "path-remove",
        }
    }
}

/// One environment operation a plan can express. There is deliberately no
/// variant for running a command or expanding a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvOp {
    /// Set `name` to `value`, exported. An empty string is a real value:
    /// after applying, the variable is present and empty.
    Set {
        /// The variable to set.
        name: EnvName,
        /// The exact value to set. Must not contain control characters.
        value: String,
    },
    /// Remove `name` from the environment while the root matches.
    Unset {
        /// The variable to remove.
        name: EnvName,
    },
    /// Prepend `entries` (in order, as one block) to `PATH`, skipping any
    /// entry already present (lexically normalized comparison). Entries
    /// must be absolute and must not contain the platform path separator.
    PathPrepend {
        /// Absolute directory entries, highest precedence last in the list
        /// being first in `PATH`.
        entries: Vec<PathBuf>,
    },
    /// Append `entries` (in order) to `PATH`, with the same dedup rule as
    /// [`EnvOp::PathPrepend`].
    PathAppend {
        /// Absolute directory entries, lowest precedence appended last.
        entries: Vec<PathBuf>,
    },
    /// Remove every `PATH` entry equal (lexically normalized) to one of
    /// `entries`. Rollback re-inserts each removed entry at its clamped
    /// original index unless an equal entry is already present again.
    PathRemove {
        /// Absolute directory entries to remove.
        entries: Vec<PathBuf>,
    },
}

impl EnvOp {
    /// The kind of this operation.
    #[must_use]
    pub const fn kind(&self) -> OpKind {
        match self {
            EnvOp::Set { .. } => OpKind::Set,
            EnvOp::Unset { .. } => OpKind::Unset,
            EnvOp::PathPrepend { .. } => OpKind::PathPrepend,
            EnvOp::PathAppend { .. } => OpKind::PathAppend,
            EnvOp::PathRemove { .. } => OpKind::PathRemove,
        }
    }

    /// The scalar variable name for `Set`/`Unset`, or `None` for path
    /// operations (which implicitly act on `PATH`).
    #[must_use]
    pub const fn scalar_name(&self) -> Option<&EnvName> {
        match self {
            EnvOp::Set { name, .. } | EnvOp::Unset { name } => Some(name),
            _ => None,
        }
    }

    /// The path entries for the three path operations, or `None` otherwise.
    #[must_use]
    pub fn entries(&self) -> Option<&[PathBuf]> {
        match self {
            EnvOp::PathPrepend { entries }
            | EnvOp::PathAppend { entries }
            | EnvOp::PathRemove { entries } => Some(entries),
            _ => None,
        }
    }
}

/// The operations applied while the working directory is at or under one
/// trusted root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootRule {
    /// Absolute root directory. [`ShellPlan::validate`] canonicalizes it
    /// (symlinks resolved); matching is component-wise at-or-under.
    pub root: PathBuf,
    /// Operations in application order. At most one scalar operation per
    /// variable name and at most one path operation per root (enforced by
    /// validation, so rollback bookkeeping stays well-defined).
    pub ops: Vec<EnvOp>,
}

impl RootRule {
    /// Builds a root rule. Validation happens in [`ShellPlan::validate`].
    pub fn new(root: PathBuf, ops: Vec<EnvOp>) -> RootRule {
        RootRule { root, ops }
    }
}

/// A declarative, versioned shell-environment plan: the value that crosses
/// the trust boundary from a caller (typically CLI flags) into rendering.
/// Fields are public for construction ergonomics; [`ShellPlan::validate`]
/// is the gate, and rendering re-validates, so an unvalidated plan can never
/// produce a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellPlan {
    /// Wire/schema version. Must equal [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Trusted roots in definition order. When roots nest, the outermost
    /// applies first regardless of definition order.
    pub roots: Vec<RootRule>,
}

impl ShellPlan {
    /// Builds a plan at the current [`SCHEMA_VERSION`]. Does not validate;
    /// call [`ShellPlan::validate`] (rendering does it for you).
    pub fn new(roots: Vec<RootRule>) -> ShellPlan {
        ShellPlan {
            schema_version: SCHEMA_VERSION,
            roots,
        }
    }

    /// Validates this plan and returns the trusted snapshot rendering and
    /// summarizing operate on: roots canonicalized and required to exist as
    /// directories, path entries lexically normalized and deduplicated
    /// within each operation (order preserved), all structural rules in
    /// [`ShellEnvErrorKind`] enforced. The original plan is not mutated.
    ///
    /// This reads filesystem metadata for the roots only (canonicalize and
    /// is-directory). It never reads the environment.
    ///
    /// # Errors
    ///
    /// Returns the first problem found as a [`ShellEnvError`] with a stable
    /// [`ShellEnvErrorKind`]. Messages echo names and paths only
    /// (sanitized and truncated), never environment values.
    pub fn validate(&self) -> Result<ValidatedPlan, ShellEnvError> {
        validate_plan(self)
    }

    /// Validates and renders this plan for `shell` in one step.
    ///
    /// # Errors
    ///
    /// Returns [`ShellEnvError`] from validation, or
    /// [`ShellEnvErrorKind::ContainsSeparator`] when a path entry contains
    /// the target shell's list separator and so cannot be represented in
    /// its `PATH`.
    #[cfg(feature = "generate")]
    #[cfg_attr(docsrs, doc(cfg(feature = "generate")))]
    pub fn render(&self, shell: Shell) -> Result<String, ShellEnvError> {
        self.validate()?.render(shell)
    }
}

/// A [`ShellPlan`] after successful [`ShellPlan::validate`]: canonical
/// roots, normalized entries, every structural rule enforced. Rendering and
/// summarizing should go through this type so invalid interpretations are
/// unrepresentable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedPlan {
    schema_version: u32,
    roots: Vec<RootRule>,
}

impl ValidatedPlan {
    /// The schema version of the source plan.
    #[must_use]
    pub const fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// The validated roots: canonical root paths and normalized,
    /// deduplicated path entries, in definition order.
    #[must_use]
    pub fn roots(&self) -> &[RootRule] {
        &self.roots
    }

    /// A value-free summary: roots, operation kinds, scalar variable
    /// **names**, and path-entry counts. Suitable for `check`/`status`
    /// output — it structurally cannot contain an environment value.
    #[must_use]
    pub fn summary(&self) -> PlanSummary {
        PlanSummary {
            schema_version: self.schema_version,
            roots: self
                .roots
                .iter()
                .map(|root| RootSummary {
                    root: root.root.clone(),
                    ops: root
                        .ops
                        .iter()
                        .map(|op| OpSummary {
                            kind: op.kind(),
                            name: op.scalar_name().map(|name| name.as_str().to_string()),
                            entry_count: op.entries().map_or(0, <[PathBuf]>::len),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Renders the opt-in integration script for `shell`.
    ///
    /// The output is a pure, deterministic function of the validated plan:
    /// rendering twice yields identical bytes, and the script ends with a
    /// newline. The script contains no dynamic execution construct and
    /// calls back into no binary at runtime; it applies and rolls back the
    /// plan inside the user's shell only.
    ///
    /// # Errors
    ///
    /// Returns [`ShellEnvErrorKind::ContainsSeparator`] when an entry
    /// contains the shell's path-list separator (`;` for PowerShell, the
    /// host separator for Nushell generated on Windows, `:` otherwise).
    #[cfg(feature = "generate")]
    #[cfg_attr(docsrs, doc(cfg(feature = "generate")))]
    pub fn render(&self, shell: Shell) -> Result<String, ShellEnvError> {
        render::render_validated(self, shell)
    }
}

/// Value-free summary of a [`ValidatedPlan`]; see [`ValidatedPlan::summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanSummary {
    /// Schema version of the summarized plan.
    pub schema_version: u32,
    /// Per-root summaries in definition order.
    pub roots: Vec<RootSummary>,
}

/// Summary of one root rule: its canonical path and value-free operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSummary {
    /// Canonical root path.
    pub root: PathBuf,
    /// Operations in application order.
    pub ops: Vec<OpSummary>,
}

/// Summary of one operation. Carries the variable name for scalar
/// operations and the entry count for path operations — never a value or
/// an entry, so it is safe to print beside a live environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpSummary {
    /// Operation kind.
    pub kind: OpKind,
    /// Scalar variable name, or `None` for path operations.
    pub name: Option<String>,
    /// Number of path entries, or `0` for scalar operations.
    pub entry_count: usize,
}

/// Stable, greppable classification of a [`ShellEnvError`]. Callers match on
/// this, never on message text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellEnvErrorKind {
    /// A variable name does not match `[A-Za-z_][A-Za-z0-9_]*` (or exceeds
    /// [`MAX_NAME_CHARS`]).
    InvalidName,
    /// A variable name is reserved: `PATH` as a scalar (path operations
    /// only), `PWD`, `OLDPWD`, `PROMPT_COMMAND`, `PS1`, `PS2`, `PS4`, `IFS`,
    /// `_`, shell hook-array names, or any name under the generated-state
    /// prefix `__AS_SHELLENV_` (compared case-insensitively).
    ReservedName,
    /// A name, value, root, or entry contains a control character (incl.
    /// NUL, newline, tab). Legal POSIX filenames with newlines are thus
    /// rejected for plan values, deliberately.
    ControlCharacter,
    /// A root or path entry is not valid UTF-8 and so cannot be represented
    /// in a generated script.
    InvalidUtf8,
    /// A root or path entry is not absolute. `~` is never expanded.
    NotAbsolute,
    /// A path entry contains the platform/shell list separator and is
    /// unrepresentable in a joined `PATH`.
    ContainsSeparator,
    /// The same canonical root appears twice in one plan.
    DuplicateRoot,
    /// Two operations in one root touch the same variable (scalar name, or
    /// a second path operation on `PATH`).
    DuplicateOp,
    /// A root does not exist at validation time.
    RootNotFound,
    /// A root exists but is not a directory.
    RootNotDirectory,
    /// A root exists but cannot be canonicalized for lack of permission.
    RootUnreadable,
    /// A root rule has no operations.
    EmptyRootOps,
    /// A path operation has no entries.
    EmptyPathEntries,
    /// The plan has no roots.
    EmptyPlan,
    /// `schema_version` is not [`SCHEMA_VERSION`].
    UnsupportedSchema,
    /// A count or length bound ([`MAX_ROOTS`], [`MAX_OPS_PER_ROOT`],
    /// [`MAX_ENTRIES_PER_OP`], [`MAX_VALUE_CHARS`], [`MAX_PATH_CHARS`]) was
    /// exceeded.
    LimitExceeded,
    /// Canonicalizing a root failed for another I/O reason; the message
    /// carries the operating system's error text (no values or paths
    /// beyond the sanitized root).
    Io,
}

impl ShellEnvErrorKind {
    /// The stable lowercase token for this kind, e.g. `"invalid_name"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            ShellEnvErrorKind::InvalidName => "invalid_name",
            ShellEnvErrorKind::ReservedName => "reserved_name",
            ShellEnvErrorKind::ControlCharacter => "control_character",
            ShellEnvErrorKind::InvalidUtf8 => "invalid_utf8",
            ShellEnvErrorKind::NotAbsolute => "not_absolute",
            ShellEnvErrorKind::ContainsSeparator => "contains_separator",
            ShellEnvErrorKind::DuplicateRoot => "duplicate_root",
            ShellEnvErrorKind::DuplicateOp => "duplicate_op",
            ShellEnvErrorKind::RootNotFound => "root_not_found",
            ShellEnvErrorKind::RootNotDirectory => "root_not_directory",
            ShellEnvErrorKind::RootUnreadable => "root_unreadable",
            ShellEnvErrorKind::EmptyRootOps => "empty_root_ops",
            ShellEnvErrorKind::EmptyPathEntries => "empty_path_entries",
            ShellEnvErrorKind::EmptyPlan => "empty_plan",
            ShellEnvErrorKind::UnsupportedSchema => "unsupported_schema",
            ShellEnvErrorKind::LimitExceeded => "limit_exceeded",
            ShellEnvErrorKind::Io => "io",
        }
    }
}

/// Failure of plan validation or rendering, with a stable
/// [`ShellEnvErrorKind`] and a human cause. Messages never contain an
/// environment value in full; echoed names and paths are sanitized
/// (control characters become `?`) and truncated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellEnvError {
    kind: ShellEnvErrorKind,
    message: String,
}

impl ShellEnvError {
    fn new(kind: ShellEnvErrorKind, message: String) -> ShellEnvError {
        ShellEnvError { kind, message }
    }

    /// The stable error kind.
    #[must_use]
    pub const fn kind(&self) -> ShellEnvErrorKind {
        self.kind
    }

    /// The human-readable cause (sanitized; never a full value).
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ShellEnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl Error for ShellEnvError {}

fn err(kind: ShellEnvErrorKind, message: String) -> ShellEnvError {
    ShellEnvError::new(kind, message)
}

/// Sanitizes an echoed token for a diagnostic: control characters become
/// `?`, and the result is truncated. Values are never passed here.
fn sanitize_token(token: &str) -> String {
    const MAX_ECHO: usize = 48;
    let mut out: String = token
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .take(MAX_ECHO)
        .collect();
    if token.chars().count() > MAX_ECHO {
        out.push_str("...");
    }
    out
}

fn check_control(value: &str, what: &str) -> Result<(), ShellEnvError> {
    if value.chars().any(char::is_control) {
        return Err(err(
            ShellEnvErrorKind::ControlCharacter,
            format!("{what} contains a control character"),
        ));
    }
    Ok(())
}

fn validate_env_name(name: &str) -> Result<(), ShellEnvError> {
    check_control(name, "variable name")?;
    let mut chars = name.chars();
    let shape_ok = name.chars().count() <= MAX_NAME_CHARS
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !shape_ok {
        return Err(err(
            ShellEnvErrorKind::InvalidName,
            format!(
                "invalid environment variable name '{}'",
                sanitize_token(name)
            ),
        ));
    }
    let upper = name.to_ascii_uppercase();
    if upper == "_" || upper.starts_with(STATE_PREFIX) || RESERVED_NAMES.contains(&upper.as_str()) {
        return Err(err(
            ShellEnvErrorKind::ReservedName,
            format!(
                "environment variable name '{}' is reserved",
                sanitize_token(name)
            ),
        ));
    }
    Ok(())
}

fn validate_value(value: &str, name: &EnvName) -> Result<(), ShellEnvError> {
    if value.chars().count() > MAX_VALUE_CHARS {
        return Err(err(
            ShellEnvErrorKind::LimitExceeded,
            format!(
                "value for {} exceeds {MAX_VALUE_CHARS} characters",
                name.as_str()
            ),
        ));
    }
    check_control(value, &format!("value for {}", name.as_str()))
}

/// The host platform's `PATH` list separator (`:` on Unix, `;` on Windows),
/// derived from the main path separator so it is correct on every target.
fn host_path_separator() -> char {
    if std::path::MAIN_SEPARATOR == '\\' {
        ';'
    } else {
        ':'
    }
}

/// Lexically normalizes an absolute path: duplicate separators and `.`
/// components dropped (the `components()` iterator already does most of
/// this), `..` resolved against preceding components without leaving the
/// root. Symlinks are not resolved — resolving an existing `PATH` entry
/// could change lookup precedence the user already has.
fn normalize_absolute(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::RootDir => out.push("/"),
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        out.push("/");
    }
    out
}

fn validate_entry(entry: &Path, separator: char) -> Result<PathBuf, ShellEnvError> {
    let text = entry.to_str().ok_or_else(|| {
        err(
            ShellEnvErrorKind::InvalidUtf8,
            "path entry is not valid UTF-8".to_string(),
        )
    })?;
    if text.chars().count() > MAX_PATH_CHARS {
        return Err(err(
            ShellEnvErrorKind::LimitExceeded,
            format!("path entry exceeds {MAX_PATH_CHARS} characters"),
        ));
    }
    check_control(text, "path entry")?;
    if text.contains(separator) {
        return Err(err(
            ShellEnvErrorKind::ContainsSeparator,
            format!(
                "path entry '{}' contains the path-list separator '{separator}'",
                sanitize_token(text)
            ),
        ));
    }
    if !entry.is_absolute() {
        return Err(err(
            ShellEnvErrorKind::NotAbsolute,
            format!("path entry '{}' is not absolute", sanitize_token(text)),
        ));
    }
    Ok(normalize_absolute(entry))
}

/// Canonicalizes a validated root, stripping the Windows verbatim prefix
/// (`\\?\`) so the spelling matches what shells report as the current
/// directory. Junction and 8.3 equivalence under that prefix is a Windows
/// live-verification item; see the crate README.
fn canonical_root(root: &Path) -> Result<PathBuf, ShellEnvError> {
    match fs::canonicalize(root) {
        Ok(path) if path.is_dir() => Ok(strip_verbatim_prefix(path)),
        Ok(_) => Err(err(
            ShellEnvErrorKind::RootNotDirectory,
            format!(
                "root '{}' is not a directory",
                sanitize_token(&root.to_string_lossy())
            ),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(err(
            ShellEnvErrorKind::RootNotFound,
            format!(
                "root '{}' does not exist",
                sanitize_token(&root.to_string_lossy())
            ),
        )),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Err(err(
            ShellEnvErrorKind::RootUnreadable,
            format!(
                "root '{}' cannot be read",
                sanitize_token(&root.to_string_lossy())
            ),
        )),
        Err(e) => Err(err(
            ShellEnvErrorKind::Io,
            format!(
                "cannot canonicalize root '{}': {}",
                sanitize_token(&root.to_string_lossy()),
                sanitize_token(&e.to_string())
            ),
        )),
    }
}

#[cfg(windows)]
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest.to_string())
    } else {
        path
    }
}

#[cfg(not(windows))]
fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    path
}

fn validate_plan(plan: &ShellPlan) -> Result<ValidatedPlan, ShellEnvError> {
    if plan.schema_version != SCHEMA_VERSION {
        return Err(err(
            ShellEnvErrorKind::UnsupportedSchema,
            format!(
                "unsupported schema_version {} (expected {SCHEMA_VERSION})",
                plan.schema_version
            ),
        ));
    }
    if plan.roots.is_empty() {
        return Err(err(
            ShellEnvErrorKind::EmptyPlan,
            "plan has no roots".to_string(),
        ));
    }
    if plan.roots.len() > MAX_ROOTS {
        return Err(err(
            ShellEnvErrorKind::LimitExceeded,
            format!("plan has more than {MAX_ROOTS} roots"),
        ));
    }

    let separator = host_path_separator();
    let mut validated_roots: Vec<RootRule> = Vec::with_capacity(plan.roots.len());

    for rule in &plan.roots {
        validate_root_shape(&rule.root)?;
        let canonical = canonical_root(&rule.root)?;
        match canonical.to_str() {
            Some(text) => check_control(text, "root path")?,
            None => {
                return Err(err(
                    ShellEnvErrorKind::InvalidUtf8,
                    "canonical root path is not valid UTF-8".to_string(),
                ));
            }
        }
        if validated_roots
            .iter()
            .any(|existing: &RootRule| existing.root == canonical)
        {
            return Err(err(
                ShellEnvErrorKind::DuplicateRoot,
                format!(
                    "root '{}' is listed more than once",
                    sanitize_token(&canonical.to_string_lossy())
                ),
            ));
        }

        if rule.ops.is_empty() {
            return Err(err(
                ShellEnvErrorKind::EmptyRootOps,
                format!(
                    "root '{}' has no operations",
                    sanitize_token(&canonical.to_string_lossy())
                ),
            ));
        }
        if rule.ops.len() > MAX_OPS_PER_ROOT {
            return Err(err(
                ShellEnvErrorKind::LimitExceeded,
                format!(
                    "root '{}' has more than {MAX_OPS_PER_ROOT} operations",
                    sanitize_token(&canonical.to_string_lossy())
                ),
            ));
        }

        let mut scalar_names: HashSet<&str> = HashSet::new();
        let mut path_op_seen = false;
        let mut validated_ops: Vec<EnvOp> = Vec::with_capacity(rule.ops.len());
        for op in &rule.ops {
            match op {
                EnvOp::Set { name, value } => {
                    validate_value(value, name)?;
                    if !scalar_names.insert(name.as_str()) {
                        return Err(err(
                            ShellEnvErrorKind::DuplicateOp,
                            format!(
                                "duplicate operation for {} in root '{}'",
                                name.as_str(),
                                sanitize_token(&canonical.to_string_lossy())
                            ),
                        ));
                    }
                    validated_ops.push(EnvOp::Set {
                        name: name.clone(),
                        value: value.clone(),
                    });
                }
                EnvOp::Unset { name } => {
                    if !scalar_names.insert(name.as_str()) {
                        return Err(err(
                            ShellEnvErrorKind::DuplicateOp,
                            format!(
                                "duplicate operation for {} in root '{}'",
                                name.as_str(),
                                sanitize_token(&canonical.to_string_lossy())
                            ),
                        ));
                    }
                    validated_ops.push(EnvOp::Unset { name: name.clone() });
                }
                EnvOp::PathPrepend { entries } | EnvOp::PathAppend { entries } => {
                    let kind = op.kind();
                    let normalized = validate_entries(entries, separator, &canonical)?;
                    if path_op_seen {
                        return Err(err(
                            ShellEnvErrorKind::DuplicateOp,
                            format!(
                                "duplicate operation for PATH in root '{}'",
                                sanitize_token(&canonical.to_string_lossy())
                            ),
                        ));
                    }
                    path_op_seen = true;
                    validated_ops.push(match kind {
                        OpKind::PathPrepend => EnvOp::PathPrepend {
                            entries: normalized,
                        },
                        _ => EnvOp::PathAppend {
                            entries: normalized,
                        },
                    });
                }
                EnvOp::PathRemove { entries } => {
                    let normalized = validate_entries(entries, separator, &canonical)?;
                    if path_op_seen {
                        return Err(err(
                            ShellEnvErrorKind::DuplicateOp,
                            format!(
                                "duplicate operation for PATH in root '{}'",
                                sanitize_token(&canonical.to_string_lossy())
                            ),
                        ));
                    }
                    path_op_seen = true;
                    validated_ops.push(EnvOp::PathRemove {
                        entries: normalized,
                    });
                }
            }
        }

        validated_roots.push(RootRule {
            root: canonical,
            ops: validated_ops,
        });
    }

    Ok(ValidatedPlan {
        schema_version: plan.schema_version,
        roots: validated_roots,
    })
}

fn validate_root_shape(root: &Path) -> Result<(), ShellEnvError> {
    let text = root.to_str().ok_or_else(|| {
        err(
            ShellEnvErrorKind::InvalidUtf8,
            "root path is not valid UTF-8".to_string(),
        )
    })?;
    if text.chars().count() > MAX_PATH_CHARS {
        return Err(err(
            ShellEnvErrorKind::LimitExceeded,
            format!("root path exceeds {MAX_PATH_CHARS} characters"),
        ));
    }
    check_control(text, "root path")?;
    if !root.is_absolute() {
        return Err(err(
            ShellEnvErrorKind::NotAbsolute,
            format!("root '{}' is not absolute", sanitize_token(text)),
        ));
    }
    Ok(())
}

/// Validates and normalizes one path operation's entries: absolute only,
/// no separator character, lexically normalized, duplicates within the
/// operation removed (first occurrence wins — runtime dedup against the
/// live `PATH` is separate).
fn validate_entries(
    entries: &[PathBuf],
    separator: char,
    canonical_root: &Path,
) -> Result<Vec<PathBuf>, ShellEnvError> {
    if entries.is_empty() {
        return Err(err(
            ShellEnvErrorKind::EmptyPathEntries,
            format!(
                "path operation in root '{}' has no entries",
                sanitize_token(&canonical_root.to_string_lossy())
            ),
        ));
    }
    if entries.len() > MAX_ENTRIES_PER_OP {
        return Err(err(
            ShellEnvErrorKind::LimitExceeded,
            format!(
                "path operation in root '{}' has more than {MAX_ENTRIES_PER_OP} entries",
                sanitize_token(&canonical_root.to_string_lossy())
            ),
        ));
    }
    let mut normalized: Vec<PathBuf> = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = validate_entry(entry, separator)?;
        if !normalized.contains(&entry) {
            normalized.push(entry);
        }
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::{
        ShellEnvErrorKind, host_path_separator, normalize_absolute, sanitize_token,
        validate_env_name,
    };
    use std::path::Path;

    // Category: critical hot path (exact assertion on a pure helper the
    // public validation surface cannot reach with this precision).
    #[test]
    fn normalize_absolute_resolves_dot_components() {
        assert_eq!(
            normalize_absolute(Path::new("/a//b/./c/../d/")),
            Path::new("/a/b/d")
        );
        assert_eq!(normalize_absolute(Path::new("/../x")), Path::new("/x"));
        assert_eq!(normalize_absolute(Path::new("/")), Path::new("/"));
        assert_eq!(normalize_absolute(Path::new("/a/b/..")), Path::new("/a"));
    }

    // Category: private-helper escape (exact output) — the token echoed in
    // diagnostics must never carry raw control characters through.
    #[test]
    fn sanitize_token_neutralizes_controls_and_truncates() {
        assert_eq!(sanitize_token("a\nb\x1b[31m"), "a?b?[31m");
        let long = "x".repeat(60);
        assert_eq!(sanitize_token(&long), format!("{}...", "x".repeat(48)));
        assert_eq!(sanitize_token("plain"), "plain");
    }

    // Category: private-helper escape (exact output) for the reserved-name
    // gate that EnvName::new exposes only as an error kind.
    #[test]
    fn validate_env_name_classifies_names() {
        assert!(validate_env_name("APP_ONE").is_ok());
        assert!(validate_env_name("_priv2").is_ok());
        assert_eq!(
            validate_env_name("1BAD").unwrap_err().kind(),
            ShellEnvErrorKind::InvalidName
        );
        assert_eq!(
            validate_env_name("HAS SPACE").unwrap_err().kind(),
            ShellEnvErrorKind::InvalidName
        );
        assert_eq!(
            validate_env_name("PATH").unwrap_err().kind(),
            ShellEnvErrorKind::ReservedName
        );
        assert_eq!(
            validate_env_name("path").unwrap_err().kind(),
            ShellEnvErrorKind::ReservedName
        );
        assert_eq!(
            validate_env_name("__AS_SHELLENV_FOO").unwrap_err().kind(),
            ShellEnvErrorKind::ReservedName
        );
        assert_eq!(
            validate_env_name("BAD\nNAME").unwrap_err().kind(),
            ShellEnvErrorKind::ControlCharacter
        );
    }

    // Category: private-helper escape (exact output).
    #[test]
    fn host_separator_matches_platform() {
        if cfg!(windows) {
            assert_eq!(host_path_separator(), ';');
        } else {
            assert_eq!(host_path_separator(), ':');
        }
    }
}
