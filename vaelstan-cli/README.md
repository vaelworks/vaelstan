# vaelstan CLI

Runnable command-line front end for the shared themes owned by this repository
(binary name: `vaelstan`). The theme definitions, validation matrix, and
CSS generation contract live in
[`vaelstan-themes`](../vaelstan-themes/README.md); shell completion
scripts are generated at build time by
[`vaelstan-command`](../vaelstan-command/README.md), and the
optional shell-environment plans are typed and rendered by
[`vaelstan-shell-env`](../vaelstan-shell-env/README.md). This crate
only parses arguments against its static tree (`src/spec.rs`), maps outcomes
to the exit-code contract below, and (for `shell-env`) converts flags to a
typed plan. It is not published and makes no release claims.

## Commands

```text
vaelstan themes list [--all]
vaelstan themes check [--all] [file]
vaelstan themes css [--pack | --all]
vaelstan themes picker [--all]
vaelstan themes prepaint [--all]
vaelstan completions <shell>
vaelstan shell-env emit --shell <shell> --root <abs-dir> [operations...]    (feature: shell-env)
vaelstan shell-env check [--shell <shell>] --root <abs-dir> [operations...] (feature: shell-env)
```

| Command | Behaviour |
|---|---|
| `themes list` | Prints the twenty-two built-in core themes sorted by ID, one per line as `id<TAB>mode` (`--all` also lists the thirty pack themes, 52 total). `system` is a consumer-side preference, never listed because it is not a theme ID. |
| `themes check` | With no file: validates all built-ins and verifies every checked-in generated artifact (CSS sheet, picker metadata, prepaint script) still matches what the registry generates from the builtin JSON (drift check), printing `ok: 22 builtin themes valid, generated parity ok`. `--all` additionally validates the pack and the extended artifacts, printing `ok: 52 themes valid (22 core + 30 pack), generated parity ok`. With a file: strictly parses and validates that single schema-v1 theme JSON (relative paths resolve against the current working directory). The file is only read, never written. The file argument is a native path: non-UTF-8 names are accepted unchanged on Unix. |
| `themes css` | Prints the deterministic generated CSS sheet for the built-ins to stdout and nothing else anywhere: the bare `:root` dark signature with its `@media (prefers-color-scheme: light)` system fallback, then one `:root[data-vael-theme="<id>"][data-theme="<mode>"]` block per theme with `color-scheme` and the font/radius structure tokens. `--pack` prints only the extension-pack sheet (named pack blocks only; inline it after the core sheet). `--all` prints the core sheet immediately followed by the pack sheet. `--pack` and `--all` together exit 2. |
| `themes picker` | Prints the deterministic generated picker metadata JSON (`picker.json` snapshot, version 2; `--all` prints the extended 52-theme `picker-extended.json`) to stdout and nothing else: v2 and legacy storage keys, system fallback pair, the legacy-skin migration table with high-contrast precedence IDs, groups, prepaint mode map, and grouped theme entries with named swatches. |
| `themes prepaint` | Prints the deterministic generated before-paint startup script (`prepaint.js` snapshot; `--all` prints the extended 52-theme script) to stdout and nothing else: it maps the stored v2 preference to its `data-vael-theme` / `data-theme` pair before first paint, migrating legacy v1 colour/skin storage on first upgrade (explicit v2 wins, then high-contrast legacy, then legacy skin, then legacy colour or `system`) and writing the resolved v2 value best-effort. |
| `completions <shell>` | Prints the static, names-only completion script for `bash`, `zsh`, `fish`, `powershell`, or `nushell` (alias `nu`) to stdout and nothing else anywhere. The scripts are generated at build time by `build.rs` (a build-dependency on `vaelstan-command` with its `completions` feature) from the same static tree this binary parses with, written to `OUT_DIR`, and embedded with `include_str!` — the generator code is never linked into the shipped binary. Install the script by hand as described in the `vaelstan-command` README (bash: source or completion directory; zsh: `_vaelstan` on `fpath` or source after `compinit`; fish: `~/.config/fish/completions/vaelstan.fish`; PowerShell: dot-source from `$PROFILE`; Nushell: `use vaelstan-completions.nu *` from `config.nu`, an autoload directory, or `source`). The offered commands always match the features this binary was built with, so `shell-env` completes only in a `shell-env` build. |
| `shell-env emit` (feature) | Prints an opt-in per-directory shell integration script for the given shell to stdout. Flags after a `--root` attach to that root; repeated path flags of one kind coalesce into one operation (at most one path operation per root — see the shell-env README). The CLI never installs anything, edits dotfiles, sources external configuration, or touches the user's environment: install the printed file by hand, as in the shell-env README. |
| `shell-env check` (feature) | Validates the same plan (including per-shell rendering) and prints roots, operation kinds, variable names, and entry counts only — never values. `--shell` defaults to `bash`. |

### Parsing, help, and the `--` escape

Arguments are parsed by `vaelstan-command` against the static tree in
`src/spec.rs` (shared with `build.rs`). `-h` / `--help` after any valid
command path prints that node's help to stdout and exits `0`; `--` ends
option parsing, so `vaelstan themes check -- -h` still names the file
`-h` (and `themes check -- --help` names the file `--help`). This is an
intentional behaviour change from the previous hand-matched parser: nested
help now wins at every leaf (`themes check -h` and `themes list --help` were
previously a file read and a usage error respectively), and help text is
generic per node rather than one shared usage block. Exit codes and
stdout/stderr placement are preserved, and usage diagnostics are
`error: <specific cause>` followed by the node's `Usage:` on stderr.

### `shell-env` operations

Each `--root <abs-dir>` starts a root; the following operation flags attach
to it: `--set NAME=VALUE`, `--unset NAME`, `--prepend <abs-dir>`,
`--append <abs-dir>`, `--remove <abs-dir>`. Roots must be absolute existing
directories (canonicalized at validation); path entries must be absolute.
Unknown shells, operations before any `--root`, and `--set` without `=` are
usage errors (exit `2`); invalid plans (relative or missing roots, reserved
or invalid variable names, duplicate operations, control characters) are
exit `1` with a stable `error: <kind>: <message>` diagnostic that never
contains a value. Without the `shell-env` feature the binary has no
`shell-env` command at all.

```sh
cargo run --locked -p vaelstan-cli --features shell-env -- shell-env emit \
  --shell bash --root /work/app --set APP_LOG_LEVEL=debug --prepend /work/app/bin
cargo run --locked -p vaelstan-cli --features shell-env -- shell-env check \
  --shell bash --root /work/app --set APP_LOG_LEVEL=debug
# ok shell=bash schema_version=1 roots=1
# root /work/app
#   set APP_LOG_LEVEL
```

## Exit codes and diagnostics

| Code | Meaning |
|---|---|
| `0` | Success (including help) |
| `1` | Invalid theme, failed validation/contrast matrix, generated-artifact drift, or invalid shell-env plan |
| `2` | Usage error (unknown/missing/extra arguments) or I/O error (for example an unreadable check file) |

Diagnostics always go to stderr as `error: <contextual message>`; stdout carries
only the command's own output, so the `css` / `picker` / `prepaint` outputs are
safe to redirect straight into their generated snapshots:

```sh
cargo run --locked -- themes css > vaelstan-themes/src/builtins/generated.css
cargo run --locked -- themes picker > vaelstan-themes/src/builtins/picker.json
cargo run --locked -- themes prepaint > vaelstan-themes/src/builtins/prepaint.js
cargo run --locked -- themes css --pack > vaelstan-themes/src/builtins/pack.css
cargo run --locked -- themes picker --all > vaelstan-themes/src/builtins/picker-extended.json
cargo run --locked -- themes prepaint --all > vaelstan-themes/src/builtins/prepaint-extended.js
cargo run --locked -- themes prepaint --all > ui/static/theme-prepaint.js
cargo run --locked -- themes check
cargo run --locked -- themes check --all
cargo run --locked -- themes list
cargo run --locked -- completions bash > _vaelstan
```

## Size record

Measured with identical release settings for baseline and final (default
workspace release profile, Rust 1.100.0, `strip -s` on a copy of the
binary, `gzip -9 -n`):

| variant | stripped bytes | gzip-9n bytes |
|---|---:|---:|
| baseline (pre-migration CLI, 9e805cf) | 644,488 | 286,995 |
| final, default features | 713,464 (+68,976) | 309,781 (+22,786) |
| final, `--all-features` (`shell-env` linked) | 958,656 (+314,168 vs baseline) | 394,345 |

The default-feature delta buys the generic static-tree parser (nested help,
structured diagnostics, native `OsStr` paths, spec validation) and the five
embedded completion scripts (~6 KiB of script text for this tree after
structural deduplication: identical leaf candidate arms are grouped per
shell, and the generated scripts are emitted flush-left with short walker
variable names; the generator code itself is verified not linked — the build
dependency is build-time only). The rows above were refreshed when the
registry grew from fourteen to twenty-two themes: the default binary gained a
further +36,848 stripped bytes (+9,612 gzipped) over the parser-migration
measurement, all of it embedded theme JSON, the larger generated snapshots,
and the migration resolver. Cold error/help formatting is outlined
rather than inlined at call sites. The `--all-features` delta over
default (+245,192 bytes) is the optional shell-env plan types and all
five script renderers; default builds link none of that code and contain
no `shell-env` command. For reference only (not comparable to the
baseline above, which was measured under the default profile), the final
default binary built independently with `opt-level=z`, LTO,
codegen-units=1, and panic=abort measures 524,600 bytes stripped
(230,952 gzipped) on this host. Sizes are for this host/target only.

## Scope

This milestone is themes, completions, and the optional shell-env edge.
The desktop, mobile, backend, and web surfaces
and the six validation samples in the root README remain planned; they will
consume these themes and commands rather than growing their own copies.
