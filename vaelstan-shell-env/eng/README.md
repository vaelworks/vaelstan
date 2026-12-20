# eng/

Automation for this crate, written in VaelJS (`.vts`) per the canonical
scripting standard (`neotales/docs` `dev:standards/scripting.md`): new
scripts use `vjs` with `vael:*` built-ins, no `node_modules` tree.

## smoke.vts

Builds the `shell-env-generate` example, renders scripts for all five
shells, and drives bash and zsh interactively in isolated child shells
(cleared environment, `HOME`/`ZDOTDIR` in a fresh temp tree, no profile
files, no network) through the scenario matrix described in the script
header: nested/sibling/jump-out reconciliation, symlinked roots, manual
edits, failed-cd atomicity, PATH prepend dedup, append to unset/empty
priors, remove rollback with indices, deleted cwd, zsh `cd -q`, bash
`PROMPT_COMMAND` registration shapes, hostile literals and directory
names, and a sentinel secret that must never be printed.

```sh
vjs eng/smoke.vts
```

fish, PowerShell, and Nushell were not installed in the authoring
environment, so their runtime behaviour is **untested** there. The script
reports absent shells as `UNTESTED` (never as passes) and, when a shell
is present on the host, syntax-checks or sources its generated script.
Exits 0 when every exercised check passes, 1 otherwise. Set
`VAELSTAN_SHELL_ENV_CARGO` to override the cargo program. The
generator example builds into the workspace target directory
(`CARGO_TARGET_DIR` or `<workspace>/target`).
