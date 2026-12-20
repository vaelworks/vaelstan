# vaelstan

Runnable single-repo reference app for the Neotales stack. It validates the specs by running them, fixes specs that fail, and owns the common themes used by all Neotales apps.

[![Neotales](https://github.com/neotales/brand/raw/main/assets/logo.png)](https://github.com/vaelworks/vaelstan)

By [x0craft](https://github.com/x0craft).

Status: **first milestone runnable.** The shared theme library (`vaelstan-themes`) and the `vaelstan` CLI (the `themes` commands, build-time-generated shell `completions` for bash/zsh/fish/PowerShell/Nushell, and the optional feature-gated `shell-env emit`/`check` — see the CLI section below) run and are tested in this repo, the first web slice (`ui/`: searchable sample workspace, editable files in lazy CodeMirror 6 by default with opt-in desktop Monaco and a textarea fallback, shared offline JSON/YAML schema intelligence for the workspace config examples, live theme switching, independent editor syntax palettes for both engines, verified in a real browser against the fake-only backend) runs here as a browser-local sample, and the local coding chat sample backend (`vaelstan-server`: loopback-only, serves `ui/build`, streams chat turns as SSE, and — behind separate opt-in gates — tails sanitized logs and persists application metrics, local sample traces, and correlated turn errors to a local SQLite sample store with a diagnostics page) runs here verified offline against a fake provider — a live OpenCode turn through it is still pending verification. The UI chat pane is wired to that backend (same-origin SSE, fake-provider verified end to end in the browser); editor saves remain browser-local. Nothing here is a published release. Every other surface and sample stays labelled planned until it runs in this repo. External foundation, Vaelx, and Laravel adapter crates referenced below are shipped at their current versions.

## Reference app (all code in this repo; themes/completions CLI, first web slice, and the loopback chat backend runnable, the rest planned)

| Surface | Form | Status |
|---|---|---|
| CLI | Rust | Runnable here (themes commands and shell completions; `shell-env` behind an opt-in feature; wider CLI surface planned) |
| Desktop | Rust with Rune, in an isolated workspace | Planned |
| Mobile | Rust | Planned |
| Backend | Rust on the foundation -> Vaelx -> Laravel layers below | Runnable here for the local chat sample only (`vaelstan-server`, loopback SSE backend on published `laravel-rust` 0.4.0, fake-verified; live OpenCode turn pending; opt-in local log tail and persisted SQLite sample metrics/traces/errors on the published `neotales-dbapi`/`neotales-migration` 0.1.2 — no SQLx, no native OTLP/SDK yet); the wider backend stays planned, adapters shipped externally (see Versions) |
| Web | SvelteKit: Svelte 5, SvelteKit 3, Tailwind v4, shadcn-svelte | Runnable here in `ui/` (sample workspace, file editing, unified whole-theme switching — thirteen ordinary themes, the high-contrast pair, and seven expressive themes with Christmas fully realised in the UI, one v2 preference, no independent skin pairing — a browser-local account/profile menu with persistent personal settings, a searchable Components catalogue at `/components` linking the working demo pages (including a labelled local fictional sign-in demo at `/sign-in` with no actual authentication, nothing sent or stored, and a local calendar at `/components/calendar` with synthetic in-memory events in five views and the shared component header; the AI File Tree entry links to `/components/ai` — see `ui/README.md`), a shipped local-demo Admin Panel at `/admin` (overview & system health, browser-local users & roles, editable demo policies, and an auto-recorded audit log — no real authentication or server authorization; rail, mobile-nav, and palette entry), chat wired to the loopback backend, Storybook 11 component catalogue (`ui/.storybook/`, stories in `ui/src/stories/` — Button/Badge/Input/Tabs/Card/Checkbox/Switch with a 52-theme + System toolbar switcher, density, and motion globals over the generated theme sheets; `pnpm --dir ui storybook` / `build-storybook`, static output git-ignored), and the opt-in log dock + diagnostics view (metrics/traces/errors tabs); editor saves browser-local) |

## Multi-platform architecture roadmap

One theme system (`vaelstan-themes`, shipped and runnable here) consumed by every surface; rendering differs per surface, token ownership never forks. Labels are honest per `AGENTS.md`: nothing is shipped until it runs in this repo.

| Layer | What | Status |
|---|---|---|
| Shared themes | 52 Vaelstan themes (22 core + 30-theme pack), generated CSS/picker/prepaint, zero-cyan + straight-border rules | Shipped here (`vaelstan-themes/`) |
| Web reusable components | shadcn-svelte primitives in `ui/src/lib/components/ui/` over `--vael-*` tokens; Storybook catalogue for core components | Shipped here (`ui/`, `.storybook/`) |
| Web app | SvelteKit sample workspace app (above) | Shipped here (`ui/`) |
| CLI | Rust `vaelstan` CLI (themes, completions, opt-in `shell-env`) applying the same themes natively | Shipped here (wider CLI surface planned) |
| Desktop | Rune (isolated workspace) + rune-kit equivalents under the same palette/rail contracts | Planned — no desktop code in this repo |
| Mobile | Rust mobile surface applying the shared themes natively | Planned — no mobile code in this repo |
| Backend | foundation -> Vaelx -> Laravel adapters (see Backend layers); `vaelstan-server` loopback sample | Sample shipped here; wider backend planned, adapters shipped externally |

Near-term web work stays inside the shipped row: extend Storybook coverage beyond the core components and keep it gate-verified (`pnpm --dir ui build-storybook`). Desktop and mobile move to shipped only when runnable samples land in this repo and pass their own gates.

## Spec feedback loop

The samples are how a spec earns trust:

1. Run the sample against the spec it exercises.
2. Where behaviour and spec disagree, fix the spec or the code in this repo, in the same change.
3. Re-run the sample. A claim that has not been run is still a plan, not a result.
4. Record the outcome here: shipped, changed, or still planned.

## Six samples (workspace search, file editing, and agent chat runnable in `ui/` + the loopback backend, fake-verified with a live model turn pending; the rest planned)

| Sample | What it validates | Status |
|---|---|---|
| OpenCode Go agent chat | Agent chat over a local backend | Runnable here (`vaelstan-server` + `ui/` chat pane; loopback SSE, fake-verified end to end, live model turn pending verification) |
| Terminal | Interactive terminal sessions | Planned |
| Workspace search | Search across a workspace | Runnable here in `ui/` (browser-local sample workspace, no backend) |
| File editing | Reading and editing files | Runnable here in `ui/` (browser-local saves only; CodeMirror 6 default, opt-in desktop Monaco, textarea fallback; one offline schema drives JSON+YAML completions, hover, and diagnostics in both engines) |
| SSH | Remote sessions over SSH | Planned |
| Docker | Container inspection and control | Planned |

Terminal, file editing, SSH, Docker, and agent actions have side effects. They inherit the retry rule below: no accidental retries, no silent repeats.

## Shared themes (owned here, runnable)

This repository owns the common themes for all Neotales apps. Every surface consumes the shared theme definitions from here instead of forking its own palette or tokens; rendering differs per surface, theme ownership does not.

The first milestone runs here: twenty-two built-in core Astra themes plus a thirty-theme opt-in extension pack (52 total) defined as strict schema-v1 JSON in `vaelstan-themes`, validated against the documented contrast matrix and the zero-cyan hue ban, with deterministic generated artifacts drift-checked against the checked-in snapshots: CSS (bare `:root` plus its `prefers-color-scheme` system fallback, per-theme selectors, `color-scheme`, chart roles; the complete core sheet ≤ 4096 bytes gzipped and the additive pack sheet ≤ 4096, ≤ 8192 combined, both inlined before paint), picker metadata v2 (grouped labels, order, named swatches, the system fallback pair, and the legacy v1-skin migration table), and the before-paint prepaint script (v2 preference with v1 skin migration). The themes are the VaelJS Jades (`shades-of-jade`, `osaka-jade`, `jade-citadel`, `jade-scroll`), the bright cobalt pair (`midnight-cobalt`, `alabaster-cobalt`), the muted silver and slate/crème pairs (`obsidian-silver`, `alabaster-silver`, `obsidian-slate`, `alabaster-creme`), the classic amethyst pair (`obsidian-amethyst`, `alabaster-amethyst`, also the `system` fallback pair) plus `vercel` (neutral near-black dark, warm-white primary action, non-scene structure), the high-contrast pair (`high-contrast-dark`, `high-contrast-light`), and the seven expressive whole themes (`winter-yuletide` labelled Christmas, `halloween`, `st-patricks`, `spring-easter` labelled Easter, `storybook` (dark midnight-indigo since its re-token, same stable ID and v1-skin migration), `pixel-chronicle`, `fantasy-christmas` — deep spruce and dark walnut guildhall, separate from classic Christmas). The pack adds Basic White/Black, all four Catppuccin flavours, all 24 shipped Omarchy palettes (labelled `· Omarchy`), Vercel Light, and the white-and-wintry-blue `white-christmas` tokens, via the opt-in `--all`/`--pack` CLI flags and additive library API; every default keeps core scope. `system` is a consumer-side preference, never a theme ID. Run them with:

```sh
cargo run --locked -- themes list
cargo run --locked -- themes check
cargo run --locked -- themes css
cargo run --locked -- themes picker
cargo run --locked -- themes prepaint
cargo run --locked -- themes css --pack
cargo run --locked -- themes css --all
cargo run --locked -- themes check --all
cargo run --locked -- completions bash
cargo run --locked -p vaelstan-cli --features shell-env -- shell-env check \
  --shell bash --root /work/app --set APP_LOG_LEVEL=debug
```

See [`vaelstan-themes/README.md`](vaelstan-themes/README.md) for the complete `--vael-*` token table and validation matrix, and [`vaelstan-cli/README.md`](vaelstan-cli/README.md) for the CLI contract and exit codes.

Separately from that 31-token app schema, the web editor carries independent syntax palettes (`ui/src/lib/editor/palettes.json`): fifteen presets — the original Violet Oasis and GitHub-inspired Light/Dark Plus palettes plus accessible adaptations of MIT-licensed upstream editor themes (Tokyo Night, Monokai, Catppuccin, Dracula, GitHub, VS Code defaults) — with Follow application as the default and high-contrast/forced-colors override. They are runnable in `ui/` today (both CodeMirror and Monaco, browser-verified); see [`ui/README.md`](ui/README.md).

- Web: `--vael-*` tokens, shadcn-svelte primitives mandatory (via `components.json`, `bits-ui`, `tailwind-variants`) instead of hand-rolled standard controls, icons from `@lucide/svelte`.
- CLI, desktop, and mobile: apply the same shared themes in their native form.
- Colour rule for every surface: zero cyan/teal/sky. HSL 165-205 is banned.

Canonical detail: [Frontend](https://github.com/neotales/docs/blob/dev/standards/frontend.md) for the `ui/` stack and component rules, [Vael themes](https://github.com/neotales/docs/blob/dev/standards/vael-themes.md) for `--vael-*` tokens, [Code ergonomics](https://github.com/neotales/docs/blob/dev/standards/code-ergonomics.md) for public Rust signatures and documentation at the point of use. The themes built from those standards for the apps live here.

## Command palette standard (all web and desktop apps)

Every Neotales web (`ui/`) and desktop (Rune) app **must** ship a command palette with the same behaviour contract. On the web this repo's `ui/` is the runnable reference; the desktop Rune sample is still planned and no desktop implementation exists here yet, so the palette rules below are normative for that surface when it is built, not a claim that it runs. A palette entry may only name something real: an actual route, view, form, settings surface, workspace file, or action the app serves — never an invented destination.

- **Opening it.** A visible trigger button (labelled, with the shortcut shown as a hint and carried as `aria-keyshortcuts`) plus the chord `Ctrl+Shift+P` / `Cmd+Shift+P` (platform label shown). Some browsers reserve the chord (Firefox private window, DevTools focus), which is why the visible button always works. Desktop apps use the same chord with their platform label.
- **What it covers.** The app's primary destinations and key forms (findable by meaningful labels and aliases for what the page edits or shows, not only URL segments), the profile form and personal settings, global settings, and — where the app has them — workspace files, save, and diagnostics actions. Quick destinations and common actions are listed first; nothing floods the initial list.
- **Themes.** All 52 shared themes plus the `System` preference are searchable and selectable from the palette (grouped by the shared picker groups), with the current preference marked. Choosing one commits **immediately** through the same theme-change path as every other picker — no navigation, no remount, drafts/caret/focus/scroll preserved, and search stays open-free: typing only filters, only an explicit selection commits. This deliberately differs from the staged appearance picker, where selecting a row stages the choice until **Apply theme** commits it and **Cancel** discards it.
- **Keyboard.** Arrow keys move through results, `Enter` runs only the highlighted command (typing never auto-submits or auto-navigates), and `Escape` closes only the palette layer, returning focus to whatever opened it — including when opened over another dialog. IME composition and key-repeat never open or run it. Dismissing a profile/settings surface opened from the palette returns focus to the persistent account trigger, never to the removed menu item or palette row that opened it.
- **Implementation.** Web apps use the shadcn-svelte `Command`/`Dialog` primitives (bits-ui keyboard, focus, and ARIA behaviour), `--vael-*` tokens, and `@lucide/svelte` icons — never a hand-rolled listbox. Desktop (Rune) apps use the native rune-kit equivalents against this same behaviour contract (real navigation, immediate theme commit, layer-correct Escape/focus return).

The web reference behaviour is exercised by `ui/tests/keyboard.test.ts` (routing, aliases, theme commit, arrow/Enter, nested Escape, IME/repeat, focus return).

## Primary navigation rail standard (all web and desktop apps)

Every web (`ui/`) and desktop (Rune) app **must** use the same primary-navigation shape as this repo's `ui/` shell (still planned, not yet built, on desktop): a labelled primary rail on the **left** whose destinations are independently collapsible to an **icon-only rail**. The toggle is an accessible button (“Collapse navigation” / “Expand navigation”, `aria-expanded` + `aria-controls`); collapsed destinations keep their accessible names and show tooltips, expanded ones show icon plus label, and the current page is always indicated (`aria-current` plus a visible marker, never colour alone). The collapsed/expanded choice is remembered best-effort (a storage failure just keeps the in-tab choice; a narrow first window may start collapsed). Narrow web windows get the same destinations from a navigation sheet instead of the rail — one destination list, no separate nav tree. Contextual panes (workspace navigator, details inspector, component sibling nav) are independent of the rail: collapsing or switching views never unmounts them or loses their state. Web implementation uses the shadcn-svelte primitives (`Button`, `Tooltip`, `Sheet`); desktop uses the rune-kit equivalents under this same contract.

## CLI parsing, completions, and optional shell-env

The CLI parses against a static command tree in the zero-dependency [`vaelstan-command`](vaelstan-command/README.md) library: `-h`/`--help` after any valid command path prints that node's help (exit 0, stdout), `--` ends option parsing (`themes check -- -h` still names the file `-h`), and usage errors exit 2 on stderr with the node's usage. `vaelstan completions <shell>` prints one of five static, names-only scripts (bash, zsh, fish, PowerShell, Nushell/`nu`) generated at build time from the same tree by the CLI's `build.rs` build-dependency — the generator code is never linked into the shipped binary, and the offered commands match the features the binary was built with.

Behind the off-by-default `shell-env` feature, `vaelstan shell-env emit`/`check` expose the typed plans of [`vaelstan-shell-env`](vaelstan-shell-env/README.md): explicit absolute `--root` directories only (operations attach to the most recent root), `check` prints roots/names/counts only and never values, and neither command installs anything, edits dotfiles, sources external configuration, or reads the process environment — `emit` prints a script for the user to install by hand. Tested boundaries: bash and zsh integrations and completions are verified live (including the isolated `vjs vaelstan-shell-env/eng/smoke.vts` matrix); fish, PowerShell, and Nushell scripts are generated and syntax-checked where a shell binary exists but remain runtime-**untested** on hosts without them. Default stripped CLI size is +32,128 bytes over the pre-migration baseline under identical release settings (see the CLI README size record); enabling `shell-env` links the five renderers and costs substantially more.

## Backend layers

Dependencies point down. Each layer depends only on the layers below it.

1. **Shared Neotales foundation (`neotales-*`).** Low-level config, database, migration, and resilience primitives with no web-framework coupling: [`rs-config`](https://github.com/neotales/rs-config), [`rs-db`](https://github.com/neotales/rs-db), [`rs-retry`](https://github.com/neotales/rs-retry).
2. **Vaelx framework-neutral modules.** Application behaviour usable from any stack: auth in [`rs-vaelx-auth`](https://github.com/neotales/rs-vaelx-auth), audit in [`rs-vaelx-audit`](https://github.com/neotales/rs-vaelx-audit).
3. **Thin Laravel adapters.** `laravel-rust` providers, container bindings, drivers, middleware, guards, and route mounts only. No domain logic belongs here.

| Area | Owns it below Laravel | Laravel adapter |
|---|---|---|
| Config | `neotales-config`: ordered layers, one immutable snapshot, per-key provenance | [`vaelx-laravel-config`](https://github.com/neotales/rs-vaelx-laravel-config): `LaravelConfigBridge`, startup `Env` hydration without `setenv`, optional reload |
| Database and migrations | `neotales-dbapi` pools/drivers and `neotales-migration`: dialects, queries, modular schema migrations | [`vaelx-laravel-dbapi`](https://github.com/neotales/rs-vaelx-laravel-dbapi): `with_dbapi`, models, `MigrationRegistry`, session/cache/queue stores |
| Resilience | `neotales-retry` / `neotales-resilience`: retry, backoff, breaker, and bulkhead policies | [`vaelx-laravel-resilience`](https://github.com/neotales/rs-vaelx-laravel-resilience): job/HTTP middleware, `ResilientHttpClient`, GCRA throttling, scheduled-task protection |
| Auth | `vaelx-auth` and stores: credentials, MFA/passkeys, API keys, RBAC, tenant scoping | `vaelx-laravel-auth` (crate in [`rs-vaelx-auth`](https://github.com/neotales/rs-vaelx-auth)): service provider, request guards, RBAC middleware, migrations |
| Audit | `vaelx-audit` pipeline and `vaelx-audit-sink-dbapi`: records, privacy minimization, hash chain | **Not yet shipped.** Use the framework-neutral crates directly; do not import a Laravel audit adapter |

Migration and session/cache/queue storage run over DBAPI. There is no `sqlx` in this stack: adapters replace Laravel's SQLx drivers, so do not enable a `sqlx` feature or dependency to fill a gap. Add the missing DBAPI/migration capability in the foundation instead.

## Opt-in combined-adapter sample (`eng/`, not a workspace surface)

`eng/laravel-combined/` preserves the combined integration gate as an opt-in sample: checked-in Rust sources plus a VaelJS runner (`vjs eng/laravel-combined/run.vts`) that generates a disposable standalone consumer against the five local sibling adapter checkouts (config, DBAPI, resilience, auth, audit) on a single published `laravel-rust` 0.4.0, verifies the tree (one framework version, no `sqlx`, local DBAPI only), and runs one Laravel application with all five providers registered — including a SQLite audit roundtrip on the shared DBAPI connection. It is **not** a workspace member, never runs under `cargo test --workspace --locked`, and no tracked manifest here carries a sibling path or patch; the generated copy (including its scratch-only DBAPI override) lives only in a disposable scratch directory. Prerequisites, invocation, and the tested-vs-untested boundary are documented in [`eng/README.md`](eng/README.md). The sample changes no shipped/version claim below: the adapters are external and consumed from local checkouts — `vaelx-laravel-audit` in particular is still unpublished (`publish = false`, pending its manual crates.io bootstrap) — so this gate is validation tooling, not a release.

## Versions: current 0.2.0, target 0.4.0

The shipped external adapters above target `laravel-rust` **0.2** (see the `laravel-rust@0.2 --no-default-features` install lines in their READMEs). **0.4.0 is the target** for those adapters, not a supported version yet.

One scoped exception runs here: the non-published, repo-local `vaelstan-server` sample backend compiles and passes its tests directly against the published `laravel-rust` **0.4.0** with default features disabled (index-verified). It uses no sibling adapters — none is released against 0.4.0 — so this changes nothing about the adapters below.

Until an adapter is migrated, tested, and released against 0.4.0, treat 0.4.0 APIs as unavailable *to that adapter* and keep it on 0.2. Support exactly one `laravel-rust` version per adapter release.

## Retries and side effects

Retry only classified transient failures of idempotent operations. A created resource, a sent message, a payment, a queue job, a terminal command, a file edit, or a Docker action must not retry by accident:

- Classify errors permanent or transient; permanent failures never retry.
- Side-effecting calls retry only behind explicit idempotency opt-in (idempotency key or deduplication), as the resilience adapter requires for `POST`/`PATCH` and queue writes.
- Keep circuit breakers inside the retry layer so each counted failure settles before the next attempt.

## Upgrade acceptance checklist

An upgrade is accepted only when every box applies or is marked not applicable with a reason:

- [ ] Planned vs shipped is accurate: no surface, sample, adapter, or version is called shipped before it runs and passes here.
- [ ] Every sample in scope was re-run after the change; any spec it contradicted was fixed in the same change.
- [ ] One framework version is named, current 0.2.0 or target 0.4.0 reached, and no doc or manifest claims the other.
- [ ] Every adapter in scope compiles and passes its tests/examples against that single `laravel-rust` version; README version pins match.
- [ ] No `sqlx` dependency or feature appears in the resolved tree or manifests.
- [ ] DBAPI migrations run from empty and from the previous schema on each claimed dialect.
- [ ] Config precedence, provenance, and reload behaviour are smoke-tested; no secret values in logs.
- [ ] Auth guard/RBAC/CSRF behaviour is smoke-tested where the auth adapter is in scope.
- [ ] Audit claims match reality: the Laravel audit adapter is described as shipped only once it exists and is tested.
- [ ] Retry classification is checked: permanent errors stop, and side effects retry only with explicit idempotency.
- [ ] Theme changes land once in the shared definitions here and are checked on each surface in scope: Svelte 5 / SvelteKit 3 / Tailwind v4 / shadcn-svelte primitives / `@lucide/svelte` on web, `--vael-*` tokens throughout, no HSL 165-205 colour anywhere.
- [ ] Links resolve, sibling READMEs were re-checked for version and feature claims, and whitespace checks are clean.
