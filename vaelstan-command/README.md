# vaelstan-command

Strict, zero-dependency command-line parsing against a static `&'static`
command tree, for Neotales CLIs. Status: **workspace library in this repo,
non-published (`0.0.0-alpha.0`)**, used by `vaelstan-cli` (including as
its build-dependency for completion generation). The crate is a library
only: it never prints, logs, reads the environment, or exits. The caller
owns `env::args_os`, output, and exit codes.

Rust 1.100.0, edition 2024, `unsafe_code = "forbid"`, and no dependencies
at all — including dev-dependencies (`cargo tree` shows only this crate).

## The shape

One specification tree drives routing, nested help, usage diagnostics,
validation, and build-time shell completions for bash, zsh, fish,
PowerShell, and Nushell:

```rust
use vaelstan_command::{
    Command, OptionKind, OptionSpec, PositionalKind, PositionalSpec,
};

static LIMIT: OptionSpec = OptionSpec {
    name: "limit", short: Some('n'), kind: OptionKind::U64,
    required: false, repeatable: false, value_name: "N",
    about: "maximum items",
};
static LIST: Command = Command {
    name: "list", about: "list items",
    subcommands: &[], options: &[LIMIT], positionals: &[],
};
static FILE: PositionalSpec = PositionalSpec {
    name: "file", kind: PositionalKind::Path,
    required: true, variadic: false,
};
static CHECK: Command = Command {
    name: "check", about: "check a file",
    subcommands: &[], options: &[], positionals: &[FILE],
};
static SPEC: Command = Command {
    name: "mini", about: "tiny CLI",
    subcommands: &[LIST, CHECK], options: &[], positionals: &[],
};
```

The root node's name is the binary name. A node with subcommands is a
branch (not itself runnable, and it may declare options that appear before
the subcommand); a node without subcommands is a leaf. Call
`SPEC.validate()` once at startup or in tests: duplicates, `help`/`-h`
collisions, non-kebab names, control characters in descriptions, bad value
names, branch positionals, required-after-optional positionals, and
non-terminal variadics are programmer errors reported there as
`SpecError`, instead of panicking or silently shadowing in `parse`.

## Parsing and exit codes

```rust
use std::process::ExitCode;
use vaelstan_command::{parse, Outcome};

fn main() -> ExitCode {
    match parse(&SPEC, &std::env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(Outcome::Help(help)) => { print!("{}", help.render()); ExitCode::SUCCESS }
        Ok(Outcome::Parsed(parsed)) => { /* dispatch on parsed.path() */ ExitCode::SUCCESS }
        Err(error) => { eprint!("{}", error.render_diagnostic()); ExitCode::from(2) }
    }
}
```

See `examples/mini` for a complete, runnable version of this wiring.

Grammar, pinned exactly:

- Long options `--limit 42`, `--limit=42`; short options `-n 42`, `-n=42`.
  Attached `-n42` and combined `-abc` shorts are usage errors. There is no
  `--no-` negation.
- A separate-form option value must not start with `-` (the single `-`
  excepted); use `--offset=-5` for negative numbers. A missing value is
  `MissingValue`, never "absent means true".
- `-` alone is a positional value. `--` ends option parsing, so
  `mini check -- -h` names the file `-h`.
- `-h`/`--help` after any valid command path (as the final token) is help
  for that node. Trailing junk after a help token is a usage error. This
  intentionally flips `check -h` from "file named -h" to help; `-- -h`
  remains the escape.
- Exact, case-sensitive matching only: no prefix matching (`lis` does not
  run `list`), no fuzzy suggestions, no hidden `--version`. Unknown
  commands, unknown arguments, duplicates of non-repeatable options,
  missing required arguments, and extras are all structured
  `UsageError`s with a stable `UsageErrorKind`, the command path, and the
  offending token. Diagnostics render `error: <specific cause>` plus that
  node's usage (with its expected commands for a branch); echoed tokens
  are sanitised (control characters become `?`, truncated to 200 chars),
  so raw newlines or ANSI escapes from argv never reach stderr.

Typed option kinds are `Flag`, `String`, `Path`, `U64`, and `I64` (decimal
parse, no coercion between kinds). Accessors on `Parsed` return `None`
for absence and for kind mismatch alike: `string(name)`, `strings(name)`,
`value_path(name)`, `value_paths(name)`, `option_u64(name)`,
`option_i64(name)`, `flag(name)`, `count(name)`, `positionals()`, plus
`path()` and `command()`. An `Ok` parse guarantees every required option
and positional on the matched path is present. `ordered_options()`
returns every occurrence in command-line order across names and nodes —
per-name accessors regroup values by name and lose that interleaving,
which order-dependent grouping (for example `shell-env` operations
attaching to the most recent `--root`) needs.

## Native paths

Command and option names are compared as `OsStr` with no lossy conversion
and no up-front cloning of argv. A positional (or option) declared `Path`
keeps the caller's `OsString` unchanged — including empty values and, on
Unix, non-UTF-8 paths, in both separate and `--opt=value` forms. `String`
values and tokens in command/flag position must be valid UTF-8, or the
error kind is `InvalidUtf8`. The empty string is a value, not absence: as
a path it reaches the caller; as a command it is unknown, not missing.

## Shell completions (build-time, five shells)

The `completions` feature adds pure generators (`Shell::Bash`, `Zsh`,
`Fish`, `PowerShell`, `Nushell`) rendering a static, names-only script
from the same tree: validated program/command/flag names only, no help or
about text, no `eval`, and no callback into the binary at completion time.
The feature is for **build-time generation only**: run the generator from
an example, xtask, generator binary, or build dependency, and keep it out
of the shipped binary (the size record in `SIZE.md` shows why). Ship the
generated files, or embed them with `include_str!` as the `mini` example
does in its default build.

```sh
# Regenerate the mini example scripts (feature-gated generator):
cargo run -p vaelstan-command --features completions --example generate-mini-completions
```

Installing the generated scripts:

- **bash**: source the `.bash` file, or copy it into a bash-completion
  directory.
- **zsh**: save it as `_mini` (the binary name) in a directory on `fpath`,
  or source it after `compinit`.
- **fish**: copy it to `~/.config/fish/completions/mini.fish`.
- **PowerShell**: dot-source the `.ps1` file from `$PROFILE`.
- **Nushell**: the script is a module of `export extern` signatures, one
  per command node, with typed parameters (`string`, `path`, `int`;
  `name?` optional, `...rest` variadic, `--flag(-s)` switches/options).
  Save it under a name other than the command itself — for example
  `mini-completions.nu` — then load it with `use mini-completions.nu *`
  in `config.nu`, place it in the first directory of
  `$nu.user-autoload-dirs`, or `source` it. Signatures are advisory:
  Nushell cannot express required flags, and incorrect required/unknown
  usage is still rejected by the binary itself.

The bash/zsh/PowerShell walkers and the generated fish helper follow the
same consumption rules as the parser: a known option in separate form
consumes the next word as its value (so a value equal to a subcommand name
never selects it), `--opt=value` is a single word, and after `--` nothing
transitions and nothing is offered — nor while an option value is being
completed. Unknown options are treated as valueless, so completion for a
malformed line is best-effort. Nushell matches its `extern` signatures
instead.

Generated scripts are deliberately dense: nodes with identical candidate
sets (typically all leaves) share one grouped candidate arm per shell,
and the bash/zsh/fish/PowerShell scripts are emitted flush-left with
short walker variable names (the templates stay indented and readable in
`src/completions.rs`; the shells ignore leading whitespace and the
generated scripts contain no here-docs or multi-line strings). This
keeps the embedded script text small when a binary embeds the scripts.
The fish walker helper is named `__<program>_path_is`.

## Size

`SIZE.md` is the pre-import standalone record: measured against a
hand-matched baseline binary built with the same toolchain and release
profile, the default-feature `mini` example (parser, help, diagnostics,
validation, and the five embedded build-time scripts; no generator linked)
was **+21,176 bytes (+8,184 gzipped)** over the baseline, within the
32 KiB delta budget, while linking the runtime generator cost +41,016
bytes and exceeded the budget — hence the build-time workflow above.
Those numbers are candidate-era and do not describe the workspace binary;
reproduce the `mini` measurement with `eng/measure-size.vts`, and see the
`vaelstan-cli` README for the workspace CLI baseline/final record.

## Verification status

Gates (Rust 1.100.0): `cargo test --workspace --locked` (this crate's
suite runs in both default and `--all-features` workspace modes),
`cargo clippy --workspace --locked --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, and `cargo tree` (zero external crates for
this library). Integration tests cover the parse/help/diagnostic matrix
at every depth, invalid specifications, hostile tokens (no panics,
sanitised diagnostics), non-UTF-8 paths per token kind, ordered-option
interleaving, golden completion scripts for all five shells, and
determinism.

Live-shell verification: bash syntax and functional completion were
exercised for real, and zsh syntax was checked, both before import and in
the workspace suite. fish, PowerShell, and Nushell were not installed in
the measurement environment, so their runtime behaviour was **not**
live-verified there; the suite includes syntax/signature smoke tests for
each that run automatically when the shell is present (and print a note
when skipped, never counting as a pass), and the Nushell output follows
the official `extern`/`generate completions` documentation. Run the suite
on a machine with those shells before relying on them.

## Workspace use

This crate is a workspace member alongside `vaelstan-cli` and
`vaelstan-themes` (not in `default-members`, so bare `cargo run`
still resolves to the CLI binary). `vaelstan-cli` depends on it
normally for parsing and as a **build-dependency** with the `completions`
feature: its `build.rs` renders the five scripts from the shared static
tree into `OUT_DIR`, and the binary embeds and serves them via
`vaelstan completions <shell>`. The `mini` example remains as a
runnable sizing probe and golden-script source.
