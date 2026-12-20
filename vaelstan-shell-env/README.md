# vaelstan-shell-env

Typed, validated shell-environment plans and generated opt-in shell
integrations for bash, zsh, fish, PowerShell, and Nushell. Status:
**workspace library in this repo, non-published (`0.0.0-alpha.0`)**,
exposed by `vaelstan-cli` behind its optional `shell-env` feature.
The library decides and renders; it never prints, logs, reads the process
environment, discovers repository configuration, edits dotfiles, or
installs anything. The caller owns argument collection, output, and exit
codes.

Rust 1.100.0, edition 2024, `unsafe_code = "forbid"`, and no dependencies
at all — including dev-dependencies (`cargo tree` shows only this crate).

## Verification status (read this first)

- **bash — verified live** in the authoring environment (bash 5.3) and
  re-verified in the workspace by `eng/smoke.vts` (77 exercised checks
  passing, isolated child shells): syntax (`bash -n`), interactive
  `PROMPT_COMMAND` reconciliation, the `shellenv-cd` function,
  nested/sibling/jump-out transitions, manual-edit preservation, PATH
  prepend/append/remove, unset/empty priors, deleted cwd, hostile
  literals and directory names, and registration shapes. Covered by
  `tests/live.rs` and `eng/smoke.vts`. The `vaelstan shell-env emit`
  edge was likewise driven end-to-end in an isolated `env -i` bash.
- **zsh — verified live** in the authoring environment (zsh 5.9) and in
  the same workspace smoke re-run: same matrix including
  `chpwd_functions`, the `precmd_functions` safety net for `cd -q`, and
  deleted-cwd deactivation.
- **fish — generated, runtime-UNTESTED.** No fish binary was present in
  the authoring environment. The script follows the documented
  `--on-variable PWD` mechanism and global (never universal) state, but
  has never been executed. Treat as unsupported until `eng/smoke.vts`
  runs on a host with fish and the runtime scenarios pass there.
- **PowerShell — generated, runtime-UNTESTED.** No PowerShell binary was
  present. The script wraps the incumbent `prompt` function and is
  written against documented behaviour only; Windows specifics
  (verbatim-prefix canonicalization, case-insensitive PATH equality, `;`
  separator handling, junction/8.3 equivalence) are specifically
  unverified.
- **Nushell — generated, runtime-UNTESTED.** No Nushell binary was
  present. Path normalization in the script is POSIX-style; Windows
  Nushell matching is expected to need work. Interactive-only by design
  (see Limitations).

"Untested" never counts as a pass: `eng/smoke.vts` reports absent shells
as `UNTESTED` and only syntax-checks or sources their scripts when the
binary exists.

## The shape

One declarative, versioned plan crosses the trust boundary; the shell
script is a rendering of it, never the source of truth:

```rust
use std::path::PathBuf;

use vaelstan_shell_env::{EnvName, EnvOp, RootRule, Shell, ShellPlan};

let plan = ShellPlan::new(vec![RootRule::new(
    PathBuf::from("/work/app"),
    vec![
        EnvOp::Set {
            name: EnvName::new("APP_LOG_LEVEL").expect("valid name"),
            value: "debug".to_string(),
        },
        EnvOp::PathPrepend {
            entries: vec![PathBuf::from("/work/app/bin")],
        },
    ],
)]);
let validated = plan.validate().expect("plan is valid"); // canonicalizes roots
let bash_hook = validated.render(Shell::Bash).expect("renders"); // `generate` feature
assert!(bash_hook.contains("APP_LOG_LEVEL"));
```

`ShellPlan::validate()` returns an opaque [`ValidatedPlan`]: roots
canonicalized (symlinks resolved) and required to exist as directories,
path entries lexically normalized and deduplicated within each operation,
and every structural rule enforced. Rendering re-validates per shell, so
an invalid plan can never produce a script. Errors are structured
`ShellEnvError`s with a stable `ShellEnvErrorKind` (`invalid_name`,
`reserved_name`, `control_character`, `not_absolute`, …); messages echo
names and paths only (sanitized, truncated), never values.

### Operations and rules

- `Set { name, value }` — empty string is a real, present value.
- `Unset { name }` — removes the variable while active.
- `PathPrepend` / `PathAppend` / `PathRemove { entries }` — the only way
  `PATH` changes. Entries must be absolute, must not contain the platform
  list separator (`:` POSIX, `;` Windows/PowerShell), and need not exist.
  At most one path operation and one scalar operation per variable name
  per root — duplicates are errors, never last-wins.
- Names match `[A-Za-z_][A-Za-z0-9_]*` and may not be reserved: `PATH` as
  a scalar, `PWD`, `OLDPWD`, `PROMPT_COMMAND`, `PS1`/`PS2`/`PS4`, `IFS`,
  `_`, shell hook-array names, or anything under the generated-state
  prefix `__AS_SHELLENV_` (compared case-insensitively, since PowerShell
  and Nushell environment keys are case-insensitive).
- Control characters (including newline, tab, NUL) in names, values, and
  paths are rejected before any quoting. Legal POSIX filenames containing
  newlines are therefore rejected for plan entries, deliberately.
- Roots are allowlisted by the caller (CLI flags or embedding code). The
  library never discovers a plan by walking up from the working directory
  and never reads a `.envrc`-style file inside a root. Validation is not
  authorization: callers decide which roots are trusted.
- Planning is for the generation host's platform: roots are canonicalized
  on the host that renders, and path separators are validated for the
  host/target shell pair. Cross-OS generation (e.g. Windows drive roots
  rendered on Linux) is unsupported.

### Summaries without values

`ValidatedPlan::summary()` returns roots, operation kinds, scalar
variable **names**, and entry counts — structurally incapable of
containing a value or a path entry. It is the safe surface for
`check`/`status`style output beside a live environment.

## How the generated integration works

A generated script is a file the **user copies into their own config
location** (below). It contains no dynamic execution construct, calls no
binary at runtime, performs no network or file writes, and never
enumerates the environment: it only ever touches names the plan names.

Every hook firing recomputes the desired state from the **current
physical directory** (`pwd -P` in bash/zsh, `pwd -P` in fish, the
FileSystem provider path in PowerShell, `realpath $env.PWD` in Nushell)
and diffs it against the active frame stack held in prefixed,
shell-local state. Desired-state reconciliation — not event counting —
makes coalesced, suppressed, or missed events harmless:

1. Matching roots are those equal to, or component-wise under, the
   physical cwd (`/work/app` does not match `/work/app2`). Desired order
   is outermost first.
2. Only the suffix beyond the common prefix changes: popping is
   innermost-first, pushing outermost-first. A jump out of two nested
   roots unwinds both; a sideways jump between sibling roots keeps the
   shared outer frame applied. An inner frame's recorded prior for a
   variable is the outer frame's applied value, so leaving the inner
   root restores the outer state, not the original environment.
3. Priors distinguish **unset**, **present-but-empty**, and **present
   with a value** — absence is never a sentinel.
4. Rollback is **delta-based**, so manual edits made inside a root
   survive leaving it:
   - `Set`: restore the prior only if the current value is still the
     applied one; otherwise keep the user's value.
   - `Unset`: restore the prior only if still unset.
   - `PathPrepend`/`PathAppend`: remove exactly the entries recorded as
     inserted at apply time (first match for prepends, last for
     appends). Entries already present at apply time (compared after
     lexical normalization: duplicate separators, `.`/`..` components,
     trailing separator) are never inserted and never recorded, so
     rollback leaves pre-existing entries alone. Pre-existing empty
     entries (`::` = current directory on POSIX) are preserved verbatim
     by split/re-join.
   - `PathRemove`: each removed occurrence is recorded as
     `(index, entry)`. Rollback reinserts the n-th recorded occurrence
     of an entry only while fewer than n equal entries are present — so
     manual re-additions are kept rather than duplicated, and multiple
     removed occurrences are all restored (at clamped indices).
   - Unset `PATH` prior: prepend/append produce the entries alone and
     roll back to unset; a present-but-empty prior rolls back to empty.
5. `cd` failure needs no special path (the directory did not change, so
   reconciliation is a no-op) — and the explicit `shellenv-cd` helper
   additionally reconciles only after a successful builtin `cd`,
   returning the builtin's own status on failure (atomic).
6. A deleted working directory fails physical resolution and is treated
   as outside all roots: everything deactivates.
7. Hook success is silent. A frame is committed to the stack only after
   its operations apply; failure never leaves a half-applied frame.

Re-sourcing the generated file is safe: hook registration dedups, and a
second `source` changes no registrations or frames.

### Per-shell registration and entry points

| Shell | Automatic hook | Explicit entry | Install (manual, by the user) |
|---|---|---|---|
| Bash | `PROMPT_COMMAND` (array append if array, scalar converted or appended; deduped) | `shellenv-cd <dir>` | `source` the file from `~/.bashrc` |
| Zsh | `chpwd_functions` plus `precmd_functions` safety net for `cd -q` | `shellenv-cd <dir>` | `source` the file from `~/.zshrc` |
| Fish | one `--on-variable PWD` function (redefinition replaces, never stacks) | `shellenv-cd <dir>` | copy to `~/.config/fish/conf.d/` |
| PowerShell | `prompt` function wrapper (incumbent saved once, marker-guarded; FileSystem locations only) | `Invoke-ShellEnvCd <dir>` | dot-source from `$PROFILE` |
| Nushell | closure appended to `$env.config.hooks.env_change.PWD` (never a string hook) | `shellenv-cd <dir>` | `source` the file from `config.nu` |

`shellenv-cd` is a new function; builtin `cd` is never overridden. In
bash and PowerShell, plain `cd` activates at the next prompt (the hook is
prompt-based), while `shellenv-cd root && cmd` activates immediately on
the same line.

### Quoting

Validation rejects control characters first; quoting is defence in
depth. Every interpolated literal passes through the per-shell escaper:
single quotes with `'\''` (bash/zsh, also POSIX-safe in fish contexts
where noted), fish escaping of `\` and `'`, PowerShell single quotes
with `''` doubling, and Nushell raw strings `r#'…'#` with the `#` count
raised until the terminator cannot occur. Values containing `'`, `"`,
`\`, `$()`, backticks, `;`, `&&`, globs, or a leading `-` round-trip as
inert literals (covered by tests and the smoke script).

## Example generator CLI and the `vaelstan` edge

The `shell-env-generate` example is a standalone edge for producing
scripts from flags. Flags after a `--root` attach to that root; repeated
path flags of one kind coalesce into a single operation. Exit codes: `0`
ok, `1` invalid plan, `2` usage or I/O. Diagnostics go to stderr;
rendered scripts and `check` output go to stdout only. `check` prints
names and entry counts only — never values.

The shipped edge is the same surface on the workspace binary, behind the
`shell-env` feature (without the feature the binary contains no
`shell-env` command and no renderer code):

```sh
cargo run --locked -p vaelstan-cli --features shell-env -- shell-env emit \
  --shell bash \
  --root /work/app --set APP_LOG_LEVEL=debug --prepend /work/app/bin \
  --root /work/app/subcrate --unset APP_LOG_LEVEL

cargo run --locked -p vaelstan-cli --features shell-env -- shell-env check \
  --shell bash --root /work/app --set APP_LOG_LEVEL=debug
# ok shell=bash schema_version=1 roots=1
# root /work/app
#   set APP_LOG_LEVEL

# The example generator, with the renderers linked explicitly:
cargo run -p vaelstan-shell-env --features generate --example shell-env-generate -- emit \
  --shell bash --root /work/app --set APP_LOG_LEVEL=debug
```

Neither edge ever installs, sources external configuration, or touches
the user's environment or dotfiles: `emit` prints the script to stdout
for the user to install by hand, and only explicit absolute `--root`
directories are accepted.

## Zero cost when disabled

Rendering is behind the `generate` feature, off by default. A consumer
that only validates and summarizes plans links none of the renderer code;
the example generator opts in with `required-features`. The types and
validation core are always available and dependency-free.

## Limitations (documented, not discovered)

- **One-prompt lag in bash and PowerShell**: plain `cd root && cmd`
  runs `cmd` before the next prompt hook fires. `shellenv-cd` (or
  `Invoke-ShellEnvCd`) is the same-line form. Zsh, fish, and Nushell
  activate on the directory change itself (fish subject to its
  documented event coalescing, healed by reconciliation at the next
  firing).
- **fish, PowerShell, Nushell are runtime-untested** (see Verification
  status). Their scripts may contain bugs that only a live host will
  reveal; the smoke script will syntax-check them there first.
- Nushell is interactive-only (`env_change` does not fire under
  `nu script.nu`/`nu -c`), hook state lives in `$env` under prefixed
  names and is therefore visible to child processes while a root is
  active, and physical matching depends on an external `realpath` on
  `PATH` — without it the reconciler deactivates everything (fail
  closed) rather than matching a logical path. Windows path matching in
  Nushell is POSIX-shaped and likely wrong until verified.
- PowerShell: if a theme later replaces the `prompt` function, the shim
  is gone and automatic reconciliation stops (explicit
  `Invoke-ShellEnvCd` keeps working). Non-FileSystem locations
  (`Registry:`, `Env:`, …) deactivate all frames.
- Per-process scope: activation state belongs to the interactive shell
  that installed the hook. Child shells inherit the applied *values* but
  start with an empty frame stack and treat inherited values as priors;
  rollback in the child restores the parent's activated environment.
- Manual-edit ambiguity (inherent to list rollback without identity
  tracking): if the user independently adds an entry identical to one a
  plan inserted, delta rollback may remove the user's copy (first match
  for prepends). This is preferable to blind snapshot restore clobbering
  every manual change, and `PATH` remove rollback is count-based to keep
  manual re-additions from being duplicated.
- Windows paths from a non-Windows generation host, junction/8.3
  equivalence, and case-insensitive dedup on Windows are unverified.

## Gates

Run from the workspace root (Rust 1.100.0):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets --all-features -- -D warnings
cargo test --workspace --locked --all-features   # includes doctests; live bash/zsh if present
cargo test --workspace --locked                  # default features (no renderers linked)
cargo tree -p vaelstan-shell-env            # zero external crates
vjs vaelstan-shell-env/eng/smoke.vts        # interactive live-shell scenarios
```

## Workspace use

This crate is a workspace member alongside `vaelstan-cli` and
`vaelstan-themes` (not in `default-members`, so bare `cargo run`
still resolves to the CLI binary). `vaelstan-cli` links it only
behind its optional `shell-env` feature, with the `generate` feature
enabled, and its `shell-env emit` / `shell-env check` commands are the
thin edge described above. The `shell-env-generate` example and
`eng/smoke.vts` remain as the standalone generator and live-shell smoke
matrix.
