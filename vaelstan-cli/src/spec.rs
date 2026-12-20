//! The static `vaelstan` command tree, shared as a single source by
//! the binary (`src/main.rs`) and the build script (`build.rs`), which
//! generates the shell completion scripts from this same tree via a
//! build-dependency on `vaelstan-command`.
//!
//! The root node's name is the binary name. Branches (`themes`, and
//! `shell-env` when the `shell-env` feature is enabled) are not runnable
//! themselves; leaves are runnable commands.

use vaelstan_command::{Command, OptionKind, OptionSpec, PositionalKind, PositionalSpec};

const THEME_FILE: PositionalSpec = PositionalSpec {
    name: "file",
    kind: PositionalKind::Path,
    required: false,
    variadic: false,
};

const ALL_FLAG: OptionSpec = OptionSpec {
    name: "all",
    short: None,
    kind: OptionKind::Flag,
    required: false,
    repeatable: false,
    value_name: "",
    about: "include the extension pack (core plus pack, 52 themes)",
};

const PACK_FLAG: OptionSpec = OptionSpec {
    name: "pack",
    short: None,
    kind: OptionKind::Flag,
    required: false,
    repeatable: false,
    value_name: "",
    about: "print only the extension-pack sheet (inline after the core sheet)",
};

const THEMES_LIST: Command = Command {
    name: "list",
    about: "list the built-in themes",
    subcommands: &[],
    options: &[ALL_FLAG],
    positionals: &[],
};

const THEMES_CHECK: Command = Command {
    name: "check",
    about: "validate the built-ins, or one theme JSON file (--all also checks pack and extended parity; a file argument always validates only that file)",
    subcommands: &[],
    options: &[ALL_FLAG],
    positionals: &[THEME_FILE],
};

const THEMES_CSS: Command = Command {
    name: "css",
    about: "print the generated CSS sheet (--pack: pack sheet only; --all: core sheet then pack sheet)",
    subcommands: &[],
    options: &[ALL_FLAG, PACK_FLAG],
    positionals: &[],
};

const THEMES_PICKER: Command = Command {
    name: "picker",
    about: "print the generated picker metadata JSON",
    subcommands: &[],
    options: &[ALL_FLAG],
    positionals: &[],
};

const THEMES_PREPAINT: Command = Command {
    name: "prepaint",
    about: "print the generated prepaint script",
    subcommands: &[],
    options: &[ALL_FLAG],
    positionals: &[],
};

const THEMES: Command = Command {
    name: "themes",
    about: "shared Astra themes",
    subcommands: &[
        THEMES_LIST,
        THEMES_CHECK,
        THEMES_CSS,
        THEMES_PICKER,
        THEMES_PREPAINT,
    ],
    options: &[],
    positionals: &[],
};

const SHELL_POSITIONAL: PositionalSpec = PositionalSpec {
    name: "shell",
    kind: PositionalKind::String,
    required: true,
    variadic: false,
};

const COMPLETIONS: Command = Command {
    name: "completions",
    about: "print shell completions for bash, zsh, fish, powershell, or nushell",
    subcommands: &[],
    options: &[],
    positionals: &[SHELL_POSITIONAL],
};

#[cfg(feature = "shell-env")]
const SHELL_REQUIRED: OptionSpec = OptionSpec {
    name: "shell",
    short: None,
    kind: OptionKind::String,
    required: true,
    repeatable: false,
    value_name: "SHELL",
    about: "target shell: bash, zsh, fish, powershell, or nushell",
};

#[cfg(feature = "shell-env")]
const SHELL_OPTIONAL: OptionSpec = OptionSpec {
    name: "shell",
    short: None,
    kind: OptionKind::String,
    required: false,
    repeatable: false,
    value_name: "SHELL",
    about: "target shell (default bash): bash, zsh, fish, powershell, or nushell",
};

#[cfg(feature = "shell-env")]
const ROOT: OptionSpec = OptionSpec {
    name: "root",
    short: None,
    kind: OptionKind::Path,
    required: true,
    repeatable: true,
    value_name: "DIR",
    about: "absolute trusted root directory; following operations attach to it",
};

#[cfg(feature = "shell-env")]
const SET: OptionSpec = OptionSpec {
    name: "set",
    short: None,
    kind: OptionKind::String,
    required: false,
    repeatable: true,
    value_name: "NAME_VALUE",
    about: "set NAME=VALUE while under the most recent --root",
};

#[cfg(feature = "shell-env")]
const UNSET: OptionSpec = OptionSpec {
    name: "unset",
    short: None,
    kind: OptionKind::String,
    required: false,
    repeatable: true,
    value_name: "NAME",
    about: "unset NAME while under the most recent --root",
};

#[cfg(feature = "shell-env")]
const PREPEND: OptionSpec = OptionSpec {
    name: "prepend",
    short: None,
    kind: OptionKind::Path,
    required: false,
    repeatable: true,
    value_name: "DIR",
    about: "prepend an absolute PATH entry for the most recent --root",
};

#[cfg(feature = "shell-env")]
const APPEND: OptionSpec = OptionSpec {
    name: "append",
    short: None,
    kind: OptionKind::Path,
    required: false,
    repeatable: true,
    value_name: "DIR",
    about: "append an absolute PATH entry for the most recent --root",
};

#[cfg(feature = "shell-env")]
const REMOVE: OptionSpec = OptionSpec {
    name: "remove",
    short: None,
    kind: OptionKind::Path,
    required: false,
    repeatable: true,
    value_name: "DIR",
    about: "remove an absolute PATH entry for the most recent --root",
};

#[cfg(feature = "shell-env")]
const SHELL_ENV_EMIT: Command = Command {
    name: "emit",
    about: "print the opt-in shell integration script for a plan",
    subcommands: &[],
    options: &[SHELL_REQUIRED, ROOT, SET, UNSET, PREPEND, APPEND, REMOVE],
    positionals: &[],
};

#[cfg(feature = "shell-env")]
const SHELL_ENV_CHECK: Command = Command {
    name: "check",
    about: "validate a plan; print roots, names, and counts only, never values",
    subcommands: &[],
    options: &[SHELL_OPTIONAL, ROOT, SET, UNSET, PREPEND, APPEND, REMOVE],
    positionals: &[],
};

#[cfg(feature = "shell-env")]
const SHELL_ENV: Command = Command {
    name: "shell-env",
    about: "opt-in per-directory shell environment plans",
    subcommands: &[SHELL_ENV_EMIT, SHELL_ENV_CHECK],
    options: &[],
    positionals: &[],
};

#[cfg(feature = "shell-env")]
static ROOT_SUBCOMMANDS: &[Command] = &[THEMES, COMPLETIONS, SHELL_ENV];

#[cfg(not(feature = "shell-env"))]
static ROOT_SUBCOMMANDS: &[Command] = &[THEMES, COMPLETIONS];

/// The `vaelstan` command tree. The root's name is the binary name.
pub(crate) static SPEC: Command = Command {
    name: "vaelstan",
    about: "shared themes and shell integrations",
    subcommands: ROOT_SUBCOMMANDS,
    options: &[],
    positionals: &[],
};
