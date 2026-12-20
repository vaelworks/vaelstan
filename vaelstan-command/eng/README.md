# eng/

Automation for this crate, written in VaelJS (`.vts`) per the canonical
scripting standard (`neotales/docs` `dev:standards/scripting.md`): new
scripts use `vjs` with `vael:*` built-ins, no `node_modules` tree.

## measure-size.vts

Reports the stripped release size of the `mini` example against a
hand-matched baseline binary and checks the default-feature delta
against the 32 KiB budget. See `../SIZE.md` for method and results.

```sh
vjs eng/measure-size.vts <baseline-binary>
```

Requires Rust (the workspace `rust-toolchain.toml` pins 1.100.0 when
rustup shims are on PATH), `strip`, and `gzip`. Builds use the workspace
target directory (`CARGO_TARGET_DIR` or `<workspace>/target`). Set
`VAELSTAN_COMMAND_CARGO` to override the cargo program. Exits 0
when the default-feature delta is within budget, 1 when it exceeds the
budget or a command fails, 2 on usage errors.
