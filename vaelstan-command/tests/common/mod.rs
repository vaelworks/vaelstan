#![allow(dead_code, unreachable_pub)]
//! Shared specifications and helpers for the integration tests. This file
//! is a module of each test crate, not a test target of its own.

#[path = "../../examples/mini/spec.rs"]
pub mod mini_spec;

use std::ffi::OsString;

use vaelstan_command::{
    Command, OptionKind, OptionSpec, Outcome, Parsed, PositionalKind, PositionalSpec, parse,
};

/// Collects string literals into owned arguments, as `env::args_os` would.
pub fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Parses and unwraps a [`Outcome::Parsed`], panicking with the diagnostic
/// on a usage error or help outcome.
pub fn parsed<'a>(spec: &'static Command, args: &'a [OsString]) -> Parsed<'a> {
    match parse(spec, args) {
        Ok(Outcome::Parsed(parsed)) => parsed,
        Ok(Outcome::Help(help)) => panic!("unexpected help:\n{}", help.render()),
        Err(error) => panic!("unexpected error:\n{}", error.render_diagnostic()),
    }
}

/// Parses owned arguments by leaking them to `'static` for the test
/// duration, so call sites can pass a temporary `os(...)` vector.
pub fn parsed_owned(spec: &'static Command, args: Vec<OsString>) -> Parsed<'static> {
    let leaked: &'static [OsString] = Box::leak(args.into_boxed_slice());
    parsed(spec, leaked)
}

const LIMIT: OptionSpec = OptionSpec {
    name: "limit",
    short: Some('n'),
    kind: OptionKind::U64,
    required: false,
    repeatable: false,
    value_name: "N",
    about: "maximum items",
};

const OFFSET: OptionSpec = OptionSpec {
    name: "offset",
    short: None,
    kind: OptionKind::I64,
    required: false,
    repeatable: false,
    value_name: "N",
    about: "signed offset",
};

const VERBOSE: OptionSpec = OptionSpec {
    name: "verbose",
    short: Some('v'),
    kind: OptionKind::Flag,
    required: false,
    repeatable: false,
    value_name: "",
    about: "be verbose",
};

const TAG: OptionSpec = OptionSpec {
    name: "tag",
    short: None,
    kind: OptionKind::String,
    required: false,
    repeatable: true,
    value_name: "WORD",
    about: "a tag",
};

const OUTPUT: OptionSpec = OptionSpec {
    name: "output",
    short: Some('o'),
    kind: OptionKind::Path,
    required: false,
    repeatable: false,
    value_name: "PATH",
    about: "output path",
};

const POLICY: OptionSpec = OptionSpec {
    name: "policy",
    short: None,
    kind: OptionKind::String,
    required: false,
    repeatable: false,
    value_name: "WORD",
    about: "a policy word",
};

const CONFIG: OptionSpec = OptionSpec {
    name: "config",
    short: None,
    kind: OptionKind::Path,
    required: false,
    repeatable: false,
    value_name: "PATH",
    about: "config path",
};

const FILE_PATH: PositionalSpec = PositionalSpec {
    name: "file",
    kind: PositionalKind::Path,
    required: true,
    variadic: false,
};

const FILE_OPTIONAL: PositionalSpec = PositionalSpec {
    name: "file",
    kind: PositionalKind::Path,
    required: false,
    variadic: false,
};

const WORD: PositionalSpec = PositionalSpec {
    name: "word",
    kind: PositionalKind::String,
    required: true,
    variadic: false,
};

const REST: PositionalSpec = PositionalSpec {
    name: "rest",
    kind: PositionalKind::String,
    required: false,
    variadic: true,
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
    options: &[LIMIT, OFFSET, VERBOSE, TAG, OUTPUT],
    positionals: &[],
};

const CHECK: Command = Command {
    name: "check",
    about: "check a file",
    subcommands: &[],
    options: &[],
    positionals: &[FILE_PATH],
};

const ECHO: Command = Command {
    name: "echo",
    about: "echo words",
    subcommands: &[],
    options: &[],
    positionals: &[WORD, REST],
};

const THEMES_LIST: Command = Command {
    name: "list",
    about: "list themes",
    subcommands: &[],
    options: &[],
    positionals: &[],
};

const THEMES_CHECK: Command = Command {
    name: "check",
    about: "check one theme",
    subcommands: &[],
    options: &[],
    positionals: &[FILE_OPTIONAL],
};

const THEMES_CSS: Command = Command {
    name: "css",
    about: "print css",
    subcommands: &[],
    options: &[],
    positionals: &[],
};

const THEMES: Command = Command {
    name: "themes",
    about: "theme commands",
    subcommands: &[THEMES_LIST, THEMES_CHECK, THEMES_CSS],
    options: &[VERBOSE, POLICY],
    positionals: &[],
};

const COMPLETIONS: Command = Command {
    name: "completions",
    about: "print completions",
    subcommands: &[],
    options: &[],
    positionals: &[SHELL],
};

/// The rich specification used by the parser tests: nested branches, a
/// branch option, a root option, typed options, and variadic positionals.
pub static SPEC: Command = Command {
    name: "mini",
    about: "test root",
    subcommands: &[LIST, CHECK, ECHO, THEMES, COMPLETIONS],
    options: &[CONFIG],
    positionals: &[],
};
