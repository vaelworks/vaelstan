//! Strict, zero-dependency parsing of command lines against a static tree.
//!
//! The caller owns argument collection (`std::env::args_os`), exit codes, and
//! all output. This library never prints, logs, reads the environment, or
//! exits: [`parse`] returns [`Outcome::Parsed`] or [`Outcome::Help`], or a
//! structured [`UsageError`] the caller renders and maps to exit code 2.
//!
//! The grammar is deliberately strict: exact case-sensitive matching, no
//! prefix matching, no fuzzy suggestions, no combined short options, no
//! `--no-` negation, and no implicit `--version`. Command and option names
//! are compared as `OsStr` without lossy conversion. Positionals declared
//! [`PositionalKind::Path`] (and options of [`OptionKind::Path`]) keep the
//! caller's native `OsString` unchanged, including non-UTF-8 Unix paths;
//! `String` values must be valid UTF-8. A `-h`/`--help` token after a valid
//! command path is help, while `--` ends option parsing so `-- -h` can name
//! a file literally `-h`.
//!
//! Validate a specification once at startup (or in tests) with
//! [`Command::validate`]; [`parse`] assumes a validated specification and
//! scans it linearly, with no hash map, regex, or global state.
//!
//! # Example
//!
//! ```
//! use std::ffi::OsString;
//!
//! use vaelstan_command::{
//!     Command, OptionKind, OptionSpec, Outcome, parse,
//! };
//!
//! static LIMIT: OptionSpec = OptionSpec {
//!     name: "limit",
//!     short: Some('n'),
//!     kind: OptionKind::U64,
//!     required: false,
//!     repeatable: false,
//!     value_name: "N",
//!     about: "maximum items",
//! };
//! static LIST: Command = Command {
//!     name: "list",
//!     about: "list items",
//!     subcommands: &[],
//!     options: &[LIMIT],
//!     positionals: &[],
//! };
//! static SPEC: Command = Command {
//!     name: "mini",
//!     about: "tiny CLI",
//!     subcommands: &[LIST],
//!     options: &[],
//!     positionals: &[],
//! };
//!
//! SPEC.validate().expect("spec is valid");
//! let args: Vec<OsString> = ["list", "--limit", "3"]
//!     .iter()
//!     .map(OsString::from)
//!     .collect();
//! match parse(&SPEC, &args) {
//!     Ok(Outcome::Parsed(parsed)) => {
//!         assert_eq!(parsed.path(), &["list"]);
//!         assert_eq!(parsed.option_u64("limit"), Some(3));
//!     }
//!     Ok(Outcome::Help(help)) => assert!(help.render().contains("Usage:")),
//!     Err(error) => panic!("{}", error.render_diagnostic()),
//! }
//! ```

#[cfg(feature = "completions")]
pub mod completions;

use std::borrow::Cow;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::Path;

/// One node of the static command tree.
///
/// The root value passed to [`parse`] and [`Command::validate`] is the
/// program itself: its [`name`](Command::name) is the binary name and is not
/// part of [`Parsed::path`]. A node with `subcommands` is a branch and must
/// be descended into (it is not itself runnable); a node without
/// subcommands is a leaf. Branches may declare options that appear before
/// the subcommand, but must not declare positionals (enforced by
/// [`Command::validate`]).
#[derive(Debug, Clone, Copy)]
pub struct Command {
    /// Command name (`"themes"`), or the binary name (`"mini"`) at the root.
    /// Subcommand names must be kebab-case; the root name must be a safe
    /// program name. Neither may be `help` (except the root's own name,
    /// which is the binary name).
    pub name: &'static str,
    /// One-line description shown in help. May be empty. Must not contain
    /// control characters. Never interpolated into shell completions.
    pub about: &'static str,
    /// Child commands in definition order; definition order is help and
    /// completion order. Empty for a leaf.
    pub subcommands: &'static [Command],
    /// Options and flags accepted at this node, in definition order.
    pub options: &'static [OptionSpec],
    /// Positional arguments accepted at this (leaf) node, in order.
    pub positionals: &'static [PositionalSpec],
}

impl Command {
    /// Validates this node, treated as the program root, and its whole tree.
    ///
    /// Fails loudly on programmer errors instead of panicking or silently
    /// shadowing during [`parse`]: duplicate command, option, short, or
    /// positional names; `help`/`-h` collisions; empty or non-kebab names;
    /// control characters in descriptions; a flag with a value name or a
    /// value option without one; a branch with positionals; a required
    /// positional after an optional one; and a non-terminal or repeated
    /// variadic positional.
    ///
    /// # Errors
    ///
    /// Returns [`SpecError`] describing the first problem found, in
    /// depth-first definition order.
    pub fn validate(&self) -> Result<(), SpecError> {
        if !is_program_name(self.name) {
            return Err(spec_error(
                self.name,
                &[],
                format!("invalid program name {:?}", self.name),
            ));
        }
        let mut path: Vec<&'static str> = Vec::new();
        validate_node(self.name, self, &mut path)
    }
}

/// One option or flag accepted at a command node.
///
/// Options always have a long name; [`short`](OptionSpec::short) is an
/// optional one-character alias. A [`OptionKind::Flag`] takes no value; every
/// other kind takes exactly one value per occurrence.
#[derive(Debug, Clone, Copy)]
pub struct OptionSpec {
    /// Long name without leading dashes, kebab-case (for example `"limit"`).
    /// Must not be `"help"`.
    pub name: &'static str,
    /// Optional short alias such as `Some('n')` for `-n`. Must be a single
    /// ASCII alphanumeric other than `'h'`.
    pub short: Option<char>,
    /// Value kind: flag, text, native path, or a decimal integer.
    pub kind: OptionKind,
    /// When true, [`parse`] fails with [`UsageErrorKind::MissingRequired`]
    /// unless the option occurs at least once on the matched path.
    pub required: bool,
    /// When true, the option may occur more than once; otherwise a second
    /// occurrence is [`UsageErrorKind::DuplicateArgument`].
    pub repeatable: bool,
    /// Placeholder shown in help for the value (for example `"N"` or
    /// `"PATH"`). Must be empty for flags and non-empty for value options.
    pub value_name: &'static str,
    /// One-line description shown in help. May be empty; must not contain
    /// control characters. Never used in shell completions.
    pub about: &'static str,
}

/// The kind of value an [`OptionSpec`] accepts.
///
/// Integer kinds parse with the standard library's decimal `parse` (so a
/// leading `+` is accepted and `-5` needs the `--name=-5` form). No silent
/// coercion happens between kinds: accessors return `None` on a kind
/// mismatch rather than converting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    /// A boolean flag that takes no value.
    Flag,
    /// A UTF-8 string value.
    String,
    /// A native path value, kept as `OsStr` unchanged.
    Path,
    /// An unsigned 64-bit decimal integer value.
    U64,
    /// A signed 64-bit decimal integer value.
    I64,
}

/// One positional argument accepted at a leaf node.
///
/// Positionals are filled in definition order. At most one may be
/// `variadic`, and it must be last; it collects every remaining positional.
#[derive(Debug, Clone, Copy)]
pub struct PositionalSpec {
    /// Kebab-case name used by [`Parsed`] accessors (for example `"file"`).
    pub name: &'static str,
    /// Whether values are UTF-8 text or native paths.
    pub kind: PositionalKind,
    /// When true, [`parse`] fails unless at least one value is supplied.
    pub required: bool,
    /// When true, this positional collects zero or more values and must be
    /// the last positional.
    pub variadic: bool,
}

/// The kind of value a [`PositionalSpec`] accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionalKind {
    /// A UTF-8 string value. Non-UTF-8 input is
    /// [`UsageErrorKind::InvalidUtf8`].
    String,
    /// A native path value, kept as `OsStr` unchanged, including empty and
    /// non-UTF-8 values.
    Path,
}

/// The successful result of [`parse`]: either a matched command with its
/// values, or a request for the help text of one node.
#[derive(Debug)]
pub enum Outcome<'a> {
    /// Arguments matched a leaf command. Borrowed values reference the
    /// caller's argument slice.
    Parsed(Parsed<'a>),
    /// A trailing `-h`/`--help` token requested help for this node. The
    /// caller writes [`Help::render`] to stdout and exits 0.
    Help(Help),
}

/// A matched leaf command and its option and positional values.
///
/// Invariant: a `Parsed` is only produced when every required option and
/// positional on the matched path is present.
///
/// Accessors return the first matching value for scalar queries. Names
/// should therefore be unique along a command path. A scalar accessor
/// returns `None` both when the name is absent and when the stored kind
/// does not match the accessor (for example `string("limit")` on a `U64`
/// option); there is no coercion between kinds.
#[derive(Debug)]
pub struct Parsed<'a> {
    program: &'static str,
    path: Vec<&'static str>,
    command: &'static Command,
    options: Vec<OptionEntry<'a>>,
    positionals: Vec<Positional<'a>>,
}

impl<'a> Parsed<'a> {
    /// The program (root) name from the specification.
    #[must_use]
    pub fn program(&self) -> &'static str {
        self.program
    }

    /// The matched subcommand path, excluding the program name; empty when
    /// the root itself is the matched leaf.
    #[must_use]
    pub fn path(&self) -> &[&'static str] {
        &self.path
    }

    /// The matched leaf command specification.
    #[must_use]
    pub fn command(&self) -> &'static Command {
        self.command
    }

    /// Whether the named flag occurred. Returns `false` when absent or
    /// when the name is not a flag.
    #[must_use]
    pub fn flag(&self, name: &str) -> bool {
        self.options
            .iter()
            .any(|entry| entry.spec.name == name && matches!(entry.value, OptionValue::Flag))
    }

    /// Number of times the named option or flag occurred (0 when absent).
    #[must_use]
    pub fn count(&self, name: &str) -> usize {
        self.options
            .iter()
            .filter(|entry| entry.spec.name == name)
            .count()
    }

    /// The first UTF-8 string value for `name`, from options or
    /// positionals, or `None` when absent or not a string value.
    #[must_use]
    pub fn string(&self, name: &str) -> Option<&'a str> {
        for entry in &self.options {
            if entry.spec.name == name
                && let OptionValue::Text(value) = entry.value
            {
                return Some(value);
            }
        }
        for positional in &self.positionals {
            if positional.spec.name == name
                && let PositionalValue::Text(value) = positional.value
            {
                return Some(value);
            }
        }
        None
    }

    /// All UTF-8 string values for `name`, in occurrence order (options
    /// before positionals), for repeatable options and variadic
    /// positionals. Empty when absent or not a string value.
    #[must_use]
    pub fn strings(&self, name: &str) -> Vec<&'a str> {
        let mut values = Vec::new();
        for entry in &self.options {
            if entry.spec.name == name
                && let OptionValue::Text(value) = entry.value
            {
                values.push(value);
            }
        }
        for positional in &self.positionals {
            if positional.spec.name == name
                && let PositionalValue::Text(value) = positional.value
            {
                values.push(value);
            }
        }
        values
    }

    /// The first native path value for `name`, from options or
    /// positionals, or `None` when absent or not a path value.
    #[must_use]
    pub fn value_path(&self, name: &str) -> Option<&Path> {
        for entry in &self.options {
            if entry.spec.name == name
                && let OptionValue::Path(value) = &entry.value
            {
                return Some(Path::new(&**value));
            }
        }
        for positional in &self.positionals {
            if positional.spec.name == name
                && let PositionalValue::Path(value) = &positional.value
            {
                return Some(Path::new(&**value));
            }
        }
        None
    }

    /// All native path values for `name`, in occurrence order (options
    /// before positionals). Empty when absent or not a path value.
    #[must_use]
    pub fn value_paths(&self, name: &str) -> Vec<&Path> {
        let mut values = Vec::new();
        for entry in &self.options {
            if entry.spec.name == name
                && let OptionValue::Path(value) = &entry.value
            {
                values.push(Path::new(&**value));
            }
        }
        for positional in &self.positionals {
            if positional.spec.name == name
                && let PositionalValue::Path(value) = &positional.value
            {
                values.push(Path::new(&**value));
            }
        }
        values
    }

    /// The first `U64` option value for `name`, or `None` when absent or
    /// not a `U64` option.
    #[must_use]
    pub fn option_u64(&self, name: &str) -> Option<u64> {
        self.options.iter().find_map(|entry| {
            if entry.spec.name == name
                && let OptionValue::U64(value) = entry.value
            {
                return Some(value);
            }
            None
        })
    }

    /// The first `I64` option value for `name`, or `None` when absent or
    /// not an `I64` option.
    #[must_use]
    pub fn option_i64(&self, name: &str) -> Option<i64> {
        self.options.iter().find_map(|entry| {
            if entry.spec.name == name
                && let OptionValue::I64(value) = entry.value
            {
                return Some(value);
            }
            None
        })
    }

    /// All positional values in the order they were supplied.
    #[must_use]
    pub fn positionals(&self) -> &[Positional<'a>] {
        &self.positionals
    }

    /// Every option occurrence in command-line order, across all nodes on
    /// the matched path.
    ///
    /// Per-name accessors such as [`string`](Parsed::string) group values
    /// by name and therefore lose the interleaving between different
    /// repeatable options; this accessor preserves it for callers whose
    /// grouping is order-dependent (for example, options that attach to
    /// the most recent preceding option). The returned occurrences borrow
    /// from this `Parsed` (path values) or from the caller's argument
    /// slice (text values) and are valid only while both live.
    #[must_use]
    pub fn ordered_options(&self) -> Vec<OptionOccurrence<'_>> {
        self.options
            .iter()
            .map(|entry| OptionOccurrence {
                spec: entry.spec,
                value: match &entry.value {
                    OptionValue::Flag => OptionOccurrenceValue::Flag,
                    OptionValue::Text(value) => OptionOccurrenceValue::Text(value),
                    OptionValue::Path(value) => OptionOccurrenceValue::Path(Path::new(&**value)),
                    OptionValue::U64(value) => OptionOccurrenceValue::U64(*value),
                    OptionValue::I64(value) => OptionOccurrenceValue::I64(*value),
                },
            })
            .collect()
    }
}

/// One option occurrence, in command-line order; see
/// [`Parsed::ordered_options`].
#[derive(Debug, Clone, Copy)]
pub struct OptionOccurrence<'a> {
    spec: &'static OptionSpec,
    value: OptionOccurrenceValue<'a>,
}

impl<'a> OptionOccurrence<'a> {
    /// The option's specification name (for example `"limit"`).
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.spec.name
    }

    /// The value supplied for this occurrence, in its declared kind. No
    /// coercion between kinds ever happens.
    #[must_use]
    pub const fn value(&self) -> OptionOccurrenceValue<'a> {
        self.value
    }
}

/// The value of one [`OptionOccurrence`], mirroring [`OptionKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionOccurrenceValue<'a> {
    /// A flag occurrence, which takes no value.
    Flag,
    /// A UTF-8 string value.
    Text(&'a str),
    /// A native path value, borrowed from the owning [`Parsed`].
    Path(&'a Path),
    /// An unsigned 64-bit decimal integer value.
    U64(u64),
    /// A signed 64-bit decimal integer value.
    I64(i64),
}

/// One supplied positional value.
#[derive(Debug)]
pub struct Positional<'a> {
    spec: &'static PositionalSpec,
    value: PositionalValue<'a>,
}

impl<'a> Positional<'a> {
    /// The positional's specification name.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.spec.name
    }

    /// The value as UTF-8 text, or `None` for a path positional.
    #[must_use]
    pub fn string(&self) -> Option<&'a str> {
        match self.value {
            PositionalValue::Text(value) => Some(value),
            PositionalValue::Path(_) => None,
        }
    }

    /// The value as a native path, or `None` for a string positional.
    #[must_use]
    pub fn value_path(&self) -> Option<&Path> {
        match &self.value {
            PositionalValue::Path(value) => Some(Path::new(&**value)),
            PositionalValue::Text(_) => None,
        }
    }
}

/// A request for the help text of one node, produced by a trailing
/// `-h`/`--help` token.
#[derive(Debug, Clone)]
pub struct Help {
    program: &'static str,
    path: Vec<&'static str>,
    command: &'static Command,
}

impl Help {
    /// The command path this help describes, excluding the program name.
    #[must_use]
    pub fn path(&self) -> &[&'static str] {
        &self.path
    }

    /// The node this help describes.
    #[must_use]
    pub fn command(&self) -> &'static Command {
        self.command
    }

    /// Renders generic per-node help: description, usage line, commands
    /// (for branches), and options including `-h, --help`. The output ends
    /// with a newline and is deterministic for a given specification.
    #[must_use]
    pub fn render(&self) -> String {
        render_help_text(self.program, &self.path, self.command)
    }
}

/// Renders the generic help text for the node at `path` in `spec`, or
/// `None` when `path` does not name a node in the tree. `path` excludes the
/// program name. This is the same text [`Help::render`] produces.
#[must_use]
pub fn render_help(spec: &'static Command, path: &[&str]) -> Option<String> {
    let mut node = spec;
    let mut names: Vec<&'static str> = Vec::with_capacity(path.len());
    for segment in path {
        node = node
            .subcommands
            .iter()
            .find(|child| child.name == *segment)?;
        names.push(node.name);
    }
    Some(render_help_text(spec.name, &names, node))
}

/// Parses `args` (excluding the program name) against the static `spec`
/// tree.
///
/// Grammar, pinned exactly: long options `--name`, `--name=value`, and
/// `--name value`; short options `-n`, `-n=value`, and `-n value` (attached
/// `-nvalue` and combined `-abc` are errors); `-` alone is a positional
/// value; `--` ends option parsing. A separate-form option value must not
/// start with `-` (other than `-` itself); use the `=` form for values such
/// as negative numbers. A `-h`/`--help` token is help only as the final
/// token after a valid command path; anything following it is an error.
///
/// `spec` must have passed [`Command::validate`]. This function performs no
/// I/O, allocates only for the result and for offending-token clones on the
/// error path, and scans siblings linearly.
///
/// # Errors
///
/// Returns a structured [`UsageError`]; the caller maps it to exit code 2.
pub fn parse<'a>(spec: &'static Command, args: &'a [OsString]) -> Result<Outcome<'a>, UsageError> {
    Parser {
        program: spec.name,
        args,
        cursor: 0,
        node: spec,
        visited: vec![spec],
        path: Vec::new(),
        options: Vec::new(),
        positionals: Vec::new(),
        after_double_dash: false,
        positional_index: 0,
    }
    .run()
}

/// A structured usage error: a stable [`UsageError::kind`], the command
/// path where parsing failed, and the offending token when there is one.
///
/// The library never prints this error. [`UsageError::render_diagnostic`]
/// returns `error: <cause>` followed by the usage of the node where parsing
/// failed (including its expected commands, for a branch), with the
/// offending token sanitised: control characters become `?` and the echoed
/// token is truncated to 200 characters.
#[derive(Debug, Clone)]
pub struct UsageError {
    kind: UsageErrorKind,
    program: &'static str,
    path: Vec<&'static str>,
    command: &'static Command,
    token: Option<OsString>,
    argument: Option<&'static str>,
    argument_is_option: bool,
}

impl UsageError {
    /// The stable error kind.
    #[must_use]
    pub fn kind(&self) -> UsageErrorKind {
        self.kind
    }

    /// The command path where parsing failed, excluding the program name.
    #[must_use]
    pub fn path(&self) -> &[&'static str] {
        &self.path
    }

    /// The offending token, when the failure is tied to one token.
    #[must_use]
    pub fn token(&self) -> Option<&OsStr> {
        self.token.as_deref()
    }

    /// The specification name of the option or positional involved, when
    /// the failure is tied to one (for example the missing required
    /// argument, or the option whose value was invalid).
    #[must_use]
    pub fn argument(&self) -> Option<&'static str> {
        self.argument
    }

    /// Renders the full diagnostic ready for stderr: an `error:` line with
    /// the specific cause, then the usage of the node where parsing failed,
    /// ending with a newline. The caller maps this to exit code 2 and
    /// writes nothing to stdout.
    #[must_use]
    pub fn render_diagnostic(&self) -> String {
        let mut out = format!("error: {self}\nUsage:\n  {}\n", self.usage_line());
        if !self.command.subcommands.is_empty() {
            out.push_str("\nCommands:\n");
            let items: Vec<(&str, &str)> = self
                .command
                .subcommands
                .iter()
                .map(|child| (child.name, child.about))
                .collect();
            push_named_lines(&mut out, &items);
        }
        out
    }

    fn usage_line(&self) -> String {
        usage_line(self.program, &self.path, self.command)
    }

    fn token_text(&self) -> String {
        self.token.as_deref().map_or_else(String::new, sanitize_os)
    }
}

impl fmt::Display for UsageError {
    /// One sanitised line stating the issue and its cause, without the
    /// `error:` prefix or usage block.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let argument = self.argument.unwrap_or_default();
        match self.kind {
            UsageErrorKind::UnknownCommand => {
                write!(f, "unknown command '{}'", self.token_text())
            }
            UsageErrorKind::UnknownArgument => {
                write!(f, "unknown argument '{}'", self.token_text())
            }
            UsageErrorKind::MissingValue => {
                write!(f, "option '--{argument}' requires a value")
            }
            UsageErrorKind::UnexpectedValue => {
                write!(f, "argument '--{argument}' does not take a value")
            }
            UsageErrorKind::InvalidValue => {
                write!(
                    f,
                    "invalid value '{}' for '--{argument}'",
                    self.token_text()
                )
            }
            UsageErrorKind::DuplicateArgument => {
                write!(f, "argument '--{argument}' may be given only once")
            }
            UsageErrorKind::UnexpectedArgument => {
                write!(f, "unexpected argument '{}'", self.token_text())
            }
            UsageErrorKind::MissingRequired => {
                if let Some(name) = self.argument {
                    if self.argument_is_option {
                        write!(f, "missing required option '--{name}'")
                    } else {
                        write!(f, "missing required argument '<{name}>'")
                    }
                } else {
                    write!(f, "missing command")
                }
            }
            UsageErrorKind::InvalidUtf8 => {
                if let Some(name) = self.argument {
                    if self.argument_is_option {
                        write!(f, "value for '--{name}' must be valid UTF-8")
                    } else {
                        write!(f, "argument '<{name}>' must be valid UTF-8")
                    }
                } else {
                    write!(f, "arguments must be valid UTF-8")
                }
            }
        }
    }
}
impl Error for UsageError {}

/// The stable kind of a [`UsageError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageErrorKind {
    /// A token in command position matched no subcommand.
    UnknownCommand,
    /// An option-like token matched no option or flag at this node.
    UnknownArgument,
    /// An option that needs a value had none (end of arguments, or the next
    /// token looks like an option).
    MissingValue,
    /// A flag was given a value, as in `--flag=value`.
    UnexpectedValue,
    /// An integer option value failed to parse.
    InvalidValue,
    /// A non-repeatable option or flag was given more than once.
    DuplicateArgument,
    /// A positional value was supplied where none is accepted, or tokens
    /// follow a help token.
    UnexpectedArgument,
    /// A required subcommand, option, or positional is absent.
    MissingRequired,
    /// A token in command, flag, or string-value position is not UTF-8.
    InvalidUtf8,
}

/// A specification error found by [`Command::validate`]. These are
/// programmer errors in the static tree, reported once at startup or in
/// tests instead of surfacing as surprising parse behaviour.
#[derive(Debug, Clone)]
pub struct SpecError {
    message: String,
    path: Vec<&'static str>,
}

impl SpecError {
    /// A human-readable description naming the offending node and name.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The subcommand path of the node containing the problem, excluding
    /// the program name; empty for a problem at the root.
    #[must_use]
    pub fn path(&self) -> &[&'static str] {
        &self.path
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for SpecError {}

#[derive(Debug)]
struct OptionEntry<'a> {
    owner: &'static Command,
    spec: &'static OptionSpec,
    value: OptionValue<'a>,
}

#[derive(Debug)]
enum OptionValue<'a> {
    Flag,
    Text(&'a str),
    Path(Cow<'a, OsStr>),
    U64(u64),
    I64(i64),
}

#[derive(Debug)]
enum PositionalValue<'a> {
    Text(&'a str),
    Path(Cow<'a, OsStr>),
}

struct Parser<'a> {
    program: &'static str,
    args: &'a [OsString],
    cursor: usize,
    node: &'static Command,
    visited: Vec<&'static Command>,
    path: Vec<&'static str>,
    options: Vec<OptionEntry<'a>>,
    positionals: Vec<Positional<'a>>,
    after_double_dash: bool,
    positional_index: usize,
}

impl<'a> Parser<'a> {
    fn run(mut self) -> Result<Outcome<'a>, UsageError> {
        while self.cursor < self.args.len() {
            let token: &'a OsString = &self.args[self.cursor];
            let text = token.to_str();
            if !self.after_double_dash {
                if matches!(text, Some("-h" | "--help")) {
                    if self.cursor + 1 != self.args.len() {
                        let junk = self.args[self.cursor + 1].clone();
                        return Err(self.error(
                            UsageErrorKind::UnexpectedArgument,
                            Some(junk),
                            None,
                            false,
                        ));
                    }
                    return Ok(Outcome::Help(Help {
                        program: self.program,
                        path: self.path,
                        command: self.node,
                    }));
                }
                if text == Some("--") {
                    self.after_double_dash = true;
                    self.cursor += 1;
                    continue;
                }
                let option_like = match text {
                    Some(value) => value.len() > 1 && value.starts_with('-'),
                    None => os_starts_with_dash(token),
                };
                if option_like {
                    let Some(value) = text else {
                        self.consume_non_utf8_option(token)?;
                        continue;
                    };
                    self.consume_option(token, value)?;
                    continue;
                }
            }
            if !self.after_double_dash && !self.node.subcommands.is_empty() {
                let Some(value) = text else {
                    return Err(self.error(
                        UsageErrorKind::InvalidUtf8,
                        Some(token.clone()),
                        None,
                        false,
                    ));
                };
                let Some(child) = self
                    .node
                    .subcommands
                    .iter()
                    .find(|child| child.name == value)
                else {
                    return Err(self.error(
                        UsageErrorKind::UnknownCommand,
                        Some(token.clone()),
                        None,
                        false,
                    ));
                };
                self.path.push(child.name);
                self.node = child;
                self.visited.push(child);
                self.positional_index = 0;
                self.cursor += 1;
                continue;
            }
            self.consume_positional(token)?;
        }
        self.finish()
    }

    fn finish(self) -> Result<Outcome<'a>, UsageError> {
        // Error construction borrows `self` fields; keep them reachable
        // through an immutable view built before `self` is moved.
        if !self.node.subcommands.is_empty() {
            return Err(self.error(UsageErrorKind::MissingRequired, None, None, false));
        }
        for owner in &self.visited {
            for option in owner.options {
                if option.required && !self.option_seen(owner, option) {
                    return Err(self.error(
                        UsageErrorKind::MissingRequired,
                        None,
                        Some(option.name),
                        true,
                    ));
                }
            }
        }
        for positional in self.node.positionals {
            if positional.required && !self.positional_seen(positional) {
                return Err(self.error(
                    UsageErrorKind::MissingRequired,
                    None,
                    Some(positional.name),
                    false,
                ));
            }
        }
        Ok(Outcome::Parsed(Parsed {
            program: self.program,
            path: self.path,
            command: self.node,
            options: self.options,
            positionals: self.positionals,
        }))
    }

    // Error construction is cold (a failed parse exits), so it is
    // outlined once instead of being inlined — with its path clone — at
    // every call site. The successful parse path never calls this.
    #[cold]
    #[inline(never)]
    fn error(
        &self,
        kind: UsageErrorKind,
        token: Option<OsString>,
        argument: Option<&'static str>,
        argument_is_option: bool,
    ) -> UsageError {
        UsageError {
            kind,
            program: self.program,
            path: self.path.clone(),
            command: self.node,
            token,
            argument,
            argument_is_option,
        }
    }

    fn option_seen(&self, owner: &'static Command, spec: &'static OptionSpec) -> bool {
        self.options
            .iter()
            .any(|entry| std::ptr::eq(entry.owner, owner) && entry.spec.name == spec.name)
    }

    fn positional_seen(&self, spec: &'static PositionalSpec) -> bool {
        self.positionals
            .iter()
            .any(|entry| entry.spec.name == spec.name)
    }

    fn consume_positional(&mut self, token: &'a OsString) -> Result<(), UsageError> {
        let Some(spec) = self.positional_slot() else {
            return Err(self.error(
                UsageErrorKind::UnexpectedArgument,
                Some(token.clone()),
                None,
                false,
            ));
        };
        let value = match spec.kind {
            PositionalKind::String => {
                let Some(value) = token.to_str() else {
                    return Err(self.error(
                        UsageErrorKind::InvalidUtf8,
                        Some(token.clone()),
                        Some(spec.name),
                        false,
                    ));
                };
                PositionalValue::Text(value)
            }
            PositionalKind::Path => PositionalValue::Path(Cow::Borrowed(token.as_os_str())),
        };
        let variadic = spec.variadic;
        self.positionals.push(Positional { spec, value });
        if !variadic {
            self.positional_index += 1;
        }
        self.cursor += 1;
        Ok(())
    }

    fn positional_slot(&self) -> Option<&'static PositionalSpec> {
        let specs = self.node.positionals;
        if self.positional_index < specs.len() {
            Some(&specs[self.positional_index])
        } else {
            specs.last().filter(|spec| spec.variadic)
        }
    }

    fn consume_option(&mut self, token: &'a OsString, text: &'a str) -> Result<(), UsageError> {
        if let Some(body) = text.strip_prefix("--") {
            let (name, assigned) = match body.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (body, None),
            };
            let Some(spec) = self.node.options.iter().find(|spec| spec.name == name) else {
                return Err(self.error(
                    UsageErrorKind::UnknownArgument,
                    Some(token.clone()),
                    None,
                    false,
                ));
            };
            return self.consume_specified_option(token, spec, assigned);
        }
        // Short form: exactly one short character, optionally `=value`.
        let rest = &text[1..];
        let mut chars = rest.chars();
        let short = chars.next().unwrap_or_default();
        let tail = &rest[short.len_utf8()..];
        let Some(spec) = self
            .node
            .options
            .iter()
            .find(|spec| spec.short == Some(short))
        else {
            return Err(self.error(
                UsageErrorKind::UnknownArgument,
                Some(token.clone()),
                None,
                false,
            ));
        };
        if spec.kind == OptionKind::Flag {
            if tail.is_empty() {
                return self.consume_specified_option(token, spec, None);
            }
            let kind = if tail.starts_with('=') {
                UsageErrorKind::UnexpectedValue
            } else {
                UsageErrorKind::UnknownArgument
            };
            return Err(self.error(kind, Some(token.clone()), Some(spec.name), true));
        }
        if tail.is_empty() {
            self.consume_specified_option(token, spec, None)
        } else if let Some(value) = tail.strip_prefix('=') {
            self.consume_specified_option(token, spec, Some(value))
        } else {
            Err(self.error(
                UsageErrorKind::UnknownArgument,
                Some(token.clone()),
                None,
                false,
            ))
        }
    }

    /// Records a matched option occurrence. Flags reject an `=`-assigned
    /// value here; value options consume their value here and advance the
    /// cursor past the token(s) they used.
    fn consume_specified_option(
        &mut self,
        token: &'a OsString,
        spec: &'static OptionSpec,
        assigned: Option<&'a str>,
    ) -> Result<(), UsageError> {
        if spec.kind == OptionKind::Flag {
            if assigned.is_some() {
                return Err(self.error(
                    UsageErrorKind::UnexpectedValue,
                    Some(token.clone()),
                    Some(spec.name),
                    true,
                ));
            }
            self.check_duplicate(spec)?;
            self.options.push(OptionEntry {
                owner: self.node,
                spec,
                value: OptionValue::Flag,
            });
            self.cursor += 1;
            return Ok(());
        }
        self.check_duplicate(spec)?;
        let (value_text, value_path) = self.take_value(token, spec, assigned)?;
        let value = self.convert_value(spec, value_text, value_path)?;
        self.options.push(OptionEntry {
            owner: self.node,
            spec,
            value,
        });
        Ok(())
    }

    /// Handles an option-like token that is not valid UTF-8. Only the
    /// `--name=value` / `-n=value` forms can be salvaged: the name bytes are
    /// matched against the (ASCII) specification and the raw value bytes
    /// are kept for path options, or rejected as invalid UTF-8 for other
    /// kinds. On non-Unix platforms such tokens are simply invalid UTF-8.
    fn consume_non_utf8_option(&mut self, token: &'a OsString) -> Result<(), UsageError> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::{OsStrExt, OsStringExt};
            let bytes = token.as_os_str().as_bytes();
            let located: Option<(&'static OptionSpec, &[u8])> = if bytes.starts_with(b"--") {
                let equals = bytes.iter().position(|byte| *byte == b'=');
                equals.and_then(|equals| {
                    let name = &bytes[2..equals];
                    let spec = self
                        .node
                        .options
                        .iter()
                        .find(|spec| spec.name.as_bytes() == name)?;
                    Some((spec, &bytes[equals + 1..]))
                })
            } else if bytes.len() >= 3 && bytes[2] == b'=' {
                let short = bytes[1] as char;
                self.node
                    .options
                    .iter()
                    .find(|spec| spec.short == Some(short))
                    .map(|spec| (spec, &bytes[3..]))
            } else {
                None
            };
            let Some((spec, value_bytes)) = located else {
                return Err(self.error(
                    UsageErrorKind::InvalidUtf8,
                    Some(token.clone()),
                    None,
                    false,
                ));
            };
            if spec.kind == OptionKind::Flag {
                return Err(self.error(
                    UsageErrorKind::UnexpectedValue,
                    Some(token.clone()),
                    Some(spec.name),
                    true,
                ));
            }
            self.check_duplicate(spec)?;
            let value = self.convert_value(
                spec,
                None,
                Cow::Owned(OsString::from_vec(value_bytes.to_vec())),
            )?;
            self.options.push(OptionEntry {
                owner: self.node,
                spec,
                value,
            });
            self.cursor += 1;
            return Ok(());
        }
        #[allow(unreachable_code)]
        Err(self.error(
            UsageErrorKind::InvalidUtf8,
            Some(token.clone()),
            None,
            false,
        ))
    }

    fn check_duplicate(&self, spec: &'static OptionSpec) -> Result<(), UsageError> {
        if !spec.repeatable && self.option_seen(self.node, spec) {
            return Err(self.error(
                UsageErrorKind::DuplicateArgument,
                None,
                Some(spec.name),
                true,
            ));
        }
        Ok(())
    }

    fn take_value(
        &mut self,
        token: &'a OsString,
        spec: &'static OptionSpec,
        assigned: Option<&'a str>,
    ) -> Result<(Option<&'a str>, Cow<'a, OsStr>), UsageError> {
        if let Some(value) = assigned {
            self.cursor += 1;
            return Ok((Some(value), Cow::Owned(OsString::from(value))));
        }
        let next_index = self.cursor + 1;
        let Some(next) = self.args.get(next_index) else {
            return Err(self.error(
                UsageErrorKind::MissingValue,
                Some(token.clone()),
                Some(spec.name),
                true,
            ));
        };
        if let Some(value) = next.to_str()
            && value.len() > 1
            && value.starts_with('-')
        {
            return Err(self.error(
                UsageErrorKind::MissingValue,
                Some(token.clone()),
                Some(spec.name),
                true,
            ));
        }
        self.cursor += 2;
        Ok((next.to_str(), Cow::Borrowed(next.as_os_str())))
    }

    fn convert_value(
        &self,
        spec: &'static OptionSpec,
        value_text: Option<&'a str>,
        value_path: Cow<'a, OsStr>,
    ) -> Result<OptionValue<'a>, UsageError> {
        match spec.kind {
            OptionKind::Flag => Ok(OptionValue::Flag),
            OptionKind::String => value_text.map_or_else(
                || {
                    Err(self.error(
                        UsageErrorKind::InvalidUtf8,
                        Some(value_path.clone().into_owned()),
                        Some(spec.name),
                        true,
                    ))
                },
                |value| Ok(OptionValue::Text(value)),
            ),
            OptionKind::Path => Ok(OptionValue::Path(value_path)),
            OptionKind::U64 => {
                let Some(value) = value_text else {
                    return Err(self.error(
                        UsageErrorKind::InvalidUtf8,
                        Some(value_path.clone().into_owned()),
                        Some(spec.name),
                        true,
                    ));
                };
                value.parse::<u64>().map_or_else(
                    |_| {
                        Err(self.error(
                            UsageErrorKind::InvalidValue,
                            Some(OsString::from(value)),
                            Some(spec.name),
                            true,
                        ))
                    },
                    |parsed| Ok(OptionValue::U64(parsed)),
                )
            }
            OptionKind::I64 => {
                let Some(value) = value_text else {
                    return Err(self.error(
                        UsageErrorKind::InvalidUtf8,
                        Some(value_path.clone().into_owned()),
                        Some(spec.name),
                        true,
                    ));
                };
                value.parse::<i64>().map_or_else(
                    |_| {
                        Err(self.error(
                            UsageErrorKind::InvalidValue,
                            Some(OsString::from(value)),
                            Some(spec.name),
                            true,
                        ))
                    },
                    |parsed| Ok(OptionValue::I64(parsed)),
                )
            }
        }
    }
}

/// Whether an OS string begins with `-` and is not exactly `-`. On Unix the
/// raw bytes decide, so a non-UTF-8 token such as `-<0xFF>` is treated as
/// option-like (and then rejected as invalid UTF-8); elsewhere only the
/// UTF-8 form can be recognised here, and non-UTF-8 tokens fall through to
/// command/positional handling where they are rejected or accepted as
/// paths according to the specification.
#[cfg(unix)]
fn os_starts_with_dash(value: &OsStr) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let bytes = value.as_bytes();
    bytes.len() > 1 && bytes[0] == b'-'
}

#[cfg(not(unix))]
fn os_starts_with_dash(value: &OsStr) -> bool {
    value
        .to_str()
        .is_some_and(|text| text.len() > 1 && text.starts_with('-'))
}

fn sanitize_os(value: &OsStr) -> String {
    let mut out = String::new();
    for (count, c) in value.to_string_lossy().chars().enumerate() {
        if count == 200 {
            break;
        }
        out.push(if c.is_control() { '?' } else { c });
    }
    out
}

fn full_name(program: &str, path: &[&'static str]) -> String {
    let mut name = String::from(program);
    for segment in path {
        name.push(' ');
        name.push_str(segment);
    }
    name
}

fn option_usage(spec: &OptionSpec) -> String {
    let mut core = format!("--{}", spec.name);
    if spec.kind != OptionKind::Flag {
        core.push_str(&format!(" <{}>", spec.value_name));
    }
    if spec.repeatable {
        core.push_str("...");
    }
    if spec.required {
        core
    } else {
        format!("[{core}]")
    }
}

fn positional_usage(spec: &PositionalSpec) -> String {
    let mut core = format!("<{}>", spec.name);
    if spec.variadic {
        core.push_str("...");
    }
    if spec.required {
        core
    } else {
        format!("[{core}]")
    }
}

fn usage_line(program: &str, path: &[&'static str], command: &Command) -> String {
    let mut line = full_name(program, path);
    for option in command.options {
        line.push(' ');
        line.push_str(&option_usage(option));
    }
    if !command.subcommands.is_empty() {
        line.push_str(" <COMMAND>");
    }
    for positional in command.positionals {
        line.push(' ');
        line.push_str(&positional_usage(positional));
    }
    line
}

/// Pushes one `  <name>[padding]  <about>\n` help line. Names reaching
/// here are validated ASCII, so byte-length padding matches the previous
/// `format!`-width rendering exactly.
fn push_padded_line(out: &mut String, name: &str, about: &str, width: usize) {
    out.push_str("  ");
    out.push_str(name);
    if about.is_empty() {
        out.push('\n');
        return;
    }
    for _ in name.len()..width {
        out.push(' ');
    }
    out.push_str("  ");
    out.push_str(about);
    out.push('\n');
}

fn push_named_lines(out: &mut String, items: &[(&str, &str)]) {
    let width = items
        .iter()
        .map(|(name, _)| name.len())
        .max()
        .unwrap_or_default();
    for (name, about) in items {
        push_padded_line(out, name, about, width);
    }
}

// Outlined: help rendering calls this in two passes, and a single copy
// is smaller than two inlined ones (help is a cold path).
#[inline(never)]
fn option_label(spec: &OptionSpec) -> String {
    let mut label = match spec.short {
        Some(short) => format!("-{short}, --{}", spec.name),
        None => format!("    --{}", spec.name),
    };
    if spec.kind != OptionKind::Flag {
        label.push_str(&format!(" <{}>", spec.value_name));
    }
    if spec.repeatable {
        label.push_str("...");
    }
    label
}

fn option_description(spec: &OptionSpec) -> String {
    let mut out = String::new();
    if !spec.about.is_empty() {
        out.push_str(spec.about);
    }
    if spec.required {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str("(required)");
    }
    if spec.repeatable {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str("(repeatable)");
    }
    out
}

fn render_help_text(program: &str, path: &[&'static str], command: &Command) -> String {
    let mut out = full_name(program, path);
    if !command.about.is_empty() {
        out.push_str(" \u{2014} ");
        out.push_str(command.about);
    }
    out.push_str("\n\nUsage:\n  ");
    out.push_str(&usage_line(program, path, command));
    out.push('\n');
    if !command.subcommands.is_empty() {
        out.push_str("\nCommands:\n");
        let items: Vec<(&str, &str)> = command
            .subcommands
            .iter()
            .map(|child| (child.name, child.about))
            .collect();
        push_named_lines(&mut out, &items);
    }
    out.push_str("\nOptions:\n");
    // Two passes over the (small) option list instead of materializing a
    // Vec of owned label/description pairs: help is a cold path.
    let help_label = "-h, --help";
    let mut width = help_label.len();
    for option in command.options {
        width = width.max(option_label(option).len());
    }
    for option in command.options {
        let label = option_label(option);
        let description = option_description(option);
        push_padded_line(&mut out, &label, &description, width);
    }
    push_padded_line(&mut out, help_label, "print help", width);
    out
}

fn spec_error(program: &str, path: &[&'static str], problem: String) -> SpecError {
    SpecError {
        message: format!("invalid spec at {}: {problem}", full_name(program, path)),
        path: path.to_vec(),
    }
}

fn validate_node(
    program: &'static str,
    node: &Command,
    path: &mut Vec<&'static str>,
) -> Result<(), SpecError> {
    if node.about.chars().any(|c| c.is_control()) {
        return Err(spec_error(
            program,
            path,
            format!("description of {:?} contains control characters", node.name),
        ));
    }
    if !node.subcommands.is_empty() && !node.positionals.is_empty() {
        return Err(spec_error(
            program,
            path,
            format!(
                "command {:?} has both subcommands and positionals",
                node.name
            ),
        ));
    }
    for (index, child) in node.subcommands.iter().enumerate() {
        if node.subcommands[..index]
            .iter()
            .any(|other| other.name == child.name)
        {
            return Err(spec_error(
                program,
                path,
                format!("duplicate command {:?}", child.name),
            ));
        }
        if child.name == "help" {
            return Err(spec_error(
                program,
                path,
                format!("command name {:?} is reserved for help", child.name),
            ));
        }
        if !is_kebab_name(child.name) {
            return Err(spec_error(
                program,
                path,
                format!("invalid command name {:?}", child.name),
            ));
        }
    }
    for (index, option) in node.options.iter().enumerate() {
        if option.name == "help" || option.short == Some('h') {
            return Err(spec_error(
                program,
                path,
                format!(
                    "option {:?} collides with the built-in help option",
                    option.name
                ),
            ));
        }
        if !is_kebab_name(option.name) {
            return Err(spec_error(
                program,
                path,
                format!("invalid option name {:?}", option.name),
            ));
        }
        if node.options[..index]
            .iter()
            .any(|other| other.name == option.name)
        {
            return Err(spec_error(
                program,
                path,
                format!("duplicate option {:?}", option.name),
            ));
        }
        if let Some(short) = option.short {
            if !short.is_ascii_alphanumeric() {
                return Err(spec_error(
                    program,
                    path,
                    format!("invalid short option {short:?} for {:?}", option.name),
                ));
            }
            if node.options[..index]
                .iter()
                .any(|other| other.short == Some(short))
            {
                return Err(spec_error(
                    program,
                    path,
                    format!("duplicate short option {short:?}"),
                ));
            }
        }
        if option.about.chars().any(|c| c.is_control()) {
            return Err(spec_error(
                program,
                path,
                format!(
                    "description of option {:?} contains control characters",
                    option.name
                ),
            ));
        }
        if option.kind == OptionKind::Flag {
            if !option.value_name.is_empty() {
                return Err(spec_error(
                    program,
                    path,
                    format!("flag {:?} must not declare a value name", option.name),
                ));
            }
        } else if !is_value_name(option.value_name) {
            return Err(spec_error(
                program,
                path,
                format!(
                    "option {:?} has an invalid value name {:?}",
                    option.name, option.value_name
                ),
            ));
        }
    }
    let mut seen_optional = false;
    let mut seen_variadic = false;
    for (index, positional) in node.positionals.iter().enumerate() {
        if positional.name == "help" {
            return Err(spec_error(
                program,
                path,
                format!("positional name {:?} is reserved for help", positional.name),
            ));
        }
        if !is_kebab_name(positional.name) {
            return Err(spec_error(
                program,
                path,
                format!("invalid positional name {:?}", positional.name),
            ));
        }
        if node.positionals[..index]
            .iter()
            .any(|other| other.name == positional.name)
        {
            return Err(spec_error(
                program,
                path,
                format!("duplicate positional {:?}", positional.name),
            ));
        }
        if node
            .options
            .iter()
            .any(|option| option.name == positional.name)
        {
            return Err(spec_error(
                program,
                path,
                format!(
                    "positional {:?} duplicates an option name at this command",
                    positional.name
                ),
            ));
        }
        if positional.required && seen_optional {
            return Err(spec_error(
                program,
                path,
                format!(
                    "required positional {:?} follows an optional positional",
                    positional.name
                ),
            ));
        }
        if !positional.required {
            seen_optional = true;
        }
        if positional.variadic {
            if seen_variadic {
                return Err(spec_error(
                    program,
                    path,
                    format!("multiple variadic positionals at {:?}", node.name),
                ));
            }
            seen_variadic = true;
            if index + 1 != node.positionals.len() {
                return Err(spec_error(
                    program,
                    path,
                    format!(
                        "variadic positional {:?} must be the last positional",
                        positional.name
                    ),
                ));
            }
        }
    }
    for child in node.subcommands {
        path.push(child.name);
        let result = validate_node(program, child, path);
        path.pop();
        result?;
    }
    Ok(())
}

fn is_kebab_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && !name.contains("--")
}

fn is_program_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !name.contains("..")
}

fn is_value_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}
