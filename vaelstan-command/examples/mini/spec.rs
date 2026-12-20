//! The `mini` demonstration specification, shared as a single source by
//! the `mini` example, the completion generator example, and the
//! integration tests (which include this file as a module).

use vaelstan_command::{Command, OptionKind, OptionSpec, PositionalKind, PositionalSpec};

const LIMIT: OptionSpec = OptionSpec {
    name: "limit",
    short: None,
    kind: OptionKind::U64,
    required: false,
    repeatable: false,
    value_name: "N",
    about: "maximum items (default 10)",
};

const FILE: PositionalSpec = PositionalSpec {
    name: "file",
    kind: PositionalKind::Path,
    required: true,
    variadic: false,
};

const SHELL: PositionalSpec = PositionalSpec {
    name: "shell",
    kind: PositionalKind::String,
    required: true,
    variadic: false,
};

const LIST: Command = Command {
    name: "list",
    about: "list items",
    subcommands: &[],
    options: &[LIMIT],
    positionals: &[],
};

const CHECK: Command = Command {
    name: "check",
    about: "check a file",
    subcommands: &[],
    options: &[],
    positionals: &[FILE],
};

const COMPLETIONS: Command = Command {
    name: "completions",
    about: "print shell completions",
    subcommands: &[],
    options: &[],
    positionals: &[SHELL],
};

pub(crate) static SPEC: Command = Command {
    name: "mini",
    about: "tiny CLI sizing probe",
    subcommands: &[LIST, CHECK, COMPLETIONS],
    options: &[],
    positionals: &[],
};
