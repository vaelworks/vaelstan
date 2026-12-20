# Incremental size record (pre-import standalone measurement)

Status: **recorded before this crate joined the `vaelstan`
workspace.** The numbers below describe the standalone candidate build of
the `mini` example under its candidate-local release profile; they are
kept as the method and budget record for the build-time-completions
decision, not as a claim about the workspace binary. For the workspace
CLI baseline/final delta, see the `vaelstan-cli` README.

Measured with Rust 1.100.0 (`rustc 1.100.0 (0ef1bc386 2026-11-09)`),
x86_64-unknown-linux-gnu, glibc-dynamic, and the release profile shared by
all binaries here (`opt-level = "z"`, `lto = true`, `codegen-units = 1`,
`panic = "abort"`, `strip = true`, `debug = false`). Numbers are stripped
file bytes (copies re-stripped with `strip -s` for measurement; builds
already strip via the profile) and `gzip -9 -n` of the same copies.
Reproduce with `vjs eng/measure-size.vts <baseline-binary>`.

The baseline is the hand-matched sizing-probe binary (`mini list`,
`check <file>`, `completions <bash|zsh|fish>` with minimal embedded
scripts) previously recorded at 293,376 bytes as built; its re-stripped
copy measures 293,368 bytes here. A hand-written static-spec variant of
the same probe measured 295,792 bytes as built (295,784 re-stripped).

| variant | bytes | delta vs baseline | gzip-9n | delta gzip |
|---|---:|---:|---:|---:|
| baseline (hand-matched) | 293,368 | — | 147,408 | — |
| hand-written static-spec probe | 295,784 | +2,416 | 148,550 | +1,142 |
| `mini` example, default features | 314,544 | **+21,176** | 155,592 | +8,184 |
| `mini` example, `--all-features` | 334,384 | +41,016 | 165,817 | +18,409 |

Budget: **32 KiB (32,768 bytes) incremental**, aspirational and measured,
not guaranteed.

- Default features — the intended shipping configuration (generic parser,
  nested help, structured diagnostics, spec validation, typed options,
  OsStr paths, and the five build-time-generated completion scripts
  embedded as text, 7,429 bytes total; no generator code linked):
  **+21,176 bytes, within budget.**
- `--all-features` additionally links the runtime completion generator
  (+19,840 bytes over the default build): **+41,016 bytes, over budget.**
  This is the measured cost of the runtime-generation design the
  build-time workflow exists to avoid; do not ship the generator feature.

Fairness notes: the baseline implements one fixed three-command surface
with minimal bash/zsh/fish script constants and no PowerShell or Nushell
script, no generic validation, and its own small env-gated bench branch
(which the `mini` example does not have, a small unmeasured advantage).
The candidate delta therefore buys a generic reusable parser plus richer
five-shell scripts, not only the probe's three commands. Sizes do not
transfer to other targets (musl, Windows, macOS) without remeasurement.

`cargo tree --locked` (default and `--all-features`) lists only
`vaelstan-command` itself: zero external crates, including dev.
