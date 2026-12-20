# vaelstan web UI

First web slice of the reference app: a searchable sample workspace with
editable files and live theme switching, built with SvelteKit as separate
reloadable views — Workspace (`/`), Logs (`/logs`), Diagnostics
(`/diagnostics`), Chat (`/chat`), Components (the searchable index at
`/components` plus its demo pages), Appearance (`/appearance`), the
Admin Panel (`/admin`, a labelled local demo — see
[Admin Panel](#admin-panel-local-demo-only) below), and the
catalogue-linked Sign-in demo (`/sign-in`) — linked
from a collapsible left navigation rail (a navigation sheet on narrow
screens). Editor saves
and the theme preference stay in the browser's local storage. There is no
actual authentication: the top-right menu is a browser-local profile only,
and the `/sign-in` route is a labelled local fictional demo that
authenticates nothing, sends nothing, and stores nothing (see
[Sign-in demo](#sign-in-demo-local-fictional-demo-only) below); it is
linked from the Components catalogue, with no header entry of its own. The
Calendar page (`/components/calendar`) is likewise reached from the
catalogue and carries the shared component header — synthetic in-memory
events in five views, nothing fetched, stored, or sent (see
[Calendar demo](#calendar-demo-local-sample-only) below).

Which artifact you built decides whether a backend exists at all (the
header shows a mode indicator for the build you are running):

- **Server build** (`pnpm build`, the default): chat, server logs, and
  diagnostics use the same-origin `vaelstan-server` APIs. Run the
  backend (see `../vaelstan-server/README.md`) and open the UI
  through it. Chat sends only the typed text to the loopback server on
  the same origin; workspace files are never shared automatically.
- **Static build** (`pnpm build:static`, and `pnpm dev`): a preview for
  static hosts with no backend. It makes no `/api/*` requests at all:
  Logs shows a bounded browser-local activity log recorded from real
  actions, Diagnostics derives counts from that log, and Chat runs a
  visibly labelled local demo (deterministic answers from the bundled
  sample files, no model connected, no `/api/*` requests). Rebuild to switch artifacts;
  both write to `build/`.

## Run

```sh
pnpm install
pnpm dev          # static-mode dev server at http://localhost:4187 (browser-local views)
pnpm build        # server-mode build in build/ (for vaelstan-server)
pnpm build:static # static-mode build in build/ (preview/static host; no backend requests)
pnpm check        # svelte-check
pnpm lint         # prettier + eslint + zero-cyan gate
pnpm test         # vitest (unit, component, axe, zero-cyan)
pnpm storybook    # Storybook dev server at http://localhost:6006 (component catalogue)
pnpm build-storybook # static Storybook build in storybook-static/ (git-ignored)
```

### Storybook (shipped)

Storybook 11 (`@storybook/sveltekit` + `@storybook/addon-a11y`, configured in
`.storybook/main.ts` / `.storybook/preview.ts`) catalogues the core
shadcn-svelte + Vaelstan components under `src/stories/` (Button, Badge,
Input, Tabs, Card, Checkbox, Switch) with working Controls for their
variants and states. The preview loads the generated Vaelstan theme sheets
(`generated.css` + `pack.css` from `vaelstan-themes`) and `src/app.css`, so
components render identically to the app — zero cyan and straight 0px
borders included. Toolbar globals switch all 52 shared themes plus System
(`data-vael-theme` / `data-theme` on `<html>`, loaded from
`picker-extended.json`), density (comfortable/compact), and motion
(normal/reduced) without reload. `pnpm build-storybook` is verified by the
gates below; the static output is git-ignored and never committed.

`VAELSTAN_BACKEND_MODE` is validated at build time (`server`,
`static`, or unset = server); an unknown value fails the build. The mode
is never probed at runtime — a static artifact simply never calls
`/api/*`. Serving the wrong artifact is visible from the header mode
label, and a server-mode build on a host with no backend ends terminally
on the first 404 instead of retrying.

Static hosting needs an SPA fallback so direct loads and reloads of
`/logs`, `/diagnostics`, `/chat`, `/sign-in`, `/components`,
`/components/forms`, `/components/lists`, `/components/ai`,
`/components/inputs`, `/components/validation`, `/components/feedback`,
`/components/navigation`, `/components/charts`, `/components/calendar`,
`/admin`, and
`/appearance` reach the app (the
build also prerenders each route to a `.html` file). Missing asset files
and `/api/*` must stay plain 404s, never the HTML shell. The nginx
equivalent of the tested rules is:

```nginx
location /api/ { default_type text/plain; return 404 "Not found.\n"; }
location ~* \.[a-z0-9]+$ { try_files $uri =404; }
location / { try_files $uri $uri.html $uri/index.html /index.html; }
```

`vaelstan-server` already follows the same rules with no server
changes: extensionless view paths fall back to `index.html`, `/api/*`
is never swallowed, and missing assets stay 404. A `favicon.ico` built
from the app icon ships in `static/`, so `/favicon.ico` resolves in
every build instead of 404ing.

## What it does

- Eight bundled example project files ("fieldnotes") in the Editor
  (`/`, labelled “Editor” in the header) Files/Search navigator: a real
  folder tree (`config`, `src`, `src/lib`) built from the canonical
  workspace paths — folders expand and collapse, file rows show only
  their names, and arrow/Home/End keys move between visible rows
  (260px aside on wide screens, a sheet on narrow ones). The same
  reusable tree component (`WorkspaceFileTree.svelte`, over the shared
  `src/lib/workspace/tree.ts` model) also drives the AI elements
  page's bundled-file tree.
- Layouts explorer (`/layouts/explorer`): directory-only navigation
  on the left (workspace root, `config`, `src`, `src/lib`) and only
  the selected folder's immediate files on the right, with a
  per-folder file filter. On wide screens the two panes are a
  shadcn-svelte Resizable split (PaneForge `paneforge@^1.0.2`:
  keyboard-operable named separator, clamped 22–55% / ≥35% panes,
  layout persisted under its `autoSaveId` with corrupt or unavailable
  storage falling back to defaults, independent scrolling per pane);
  on narrow screens they stack folders-above-files in the same
  reading order. “Open in Editor” switches the persistent editor to
  the file by client-side navigation — drafts in every file are
  kept, never discarded — and the editor is never remounted by a
  resize.
- Literal, case-insensitive search over the current file contents —
  including unsaved edits. Selecting a result jumps the editor caret to
  the match.
- One active file at a time in a line-numbered editor with per-file
  drafts, dirty indicators, Save (button or Cmd/Ctrl+S), and Reset behind
  a confirmation. Saved content persists in local storage; storage
  failures are shown instead of hiding the draft. Reset rebuilds the
  document with fresh undo history, so discarded edits cannot be undone
  back. Pressing Escape inside the editor moves focus to the editor
  picker in the toolbar (a visible "Esc to editor controls" hint and an
  `aria-describedby` name it; engine popups still dismiss on their first
  Escape). In the plain-text fallback, Tab indents in place while
  Shift+Tab is left to native reverse focus traversal and never rewrites
  the selection. The editor lives in the persistent shell layout, hidden
  (not unmounted) on other views, so navigating away and back preserves
  the draft, caret, scroll, and undo history as well as chat drafts per
  conversation; a hard reload starts those drafts fresh, while saved
  chat conversations (only when the user chose to save them — see the
  Chat view below) are restored from browser storage.
- Two editor engines behind a labelled picker in the editor toolbar:
  CodeMirror 6 by default (lazy-loaded), Monaco only on explicit choice
  with a fine pointer — never on touch, where the option is disabled —
  and a plain-textarea fallback if an engine fails to load. Switching
  engines keeps the document, caret, and focus; undo history does not
  transfer. Theme switches restyle either editor from the same
  `--vael-*` tokens (syntax colours included) without remounting.
  One shared path mapping (`src/lib/editor/languages.ts`) tokenizes the
  same files the same way in both engines: JSON/YAML plus the JavaScript
  family (`js`/`jsx`/`mjs`/`cjs` and `ts`/`tsx`/`mts`/`cts`), coloured by
  the same palette roles in Follow-application and preset palettes —
  TypeScript files are syntax-coloured, not plain text. Both engines
  now carry real offline JS/TS intelligence over one shared project
  model — the current workspace drafts, snapshot-bounded (64 files,
  256 KB each) with stale responses discarded: Monaco registers its
  real TypeScript/JavaScript languages and serves them from the
  bundled local TypeScript worker (same-origin build output, never a
  CDN), fed with a model per sibling draft so cross-file imports
  resolve and semantic diagnostics run (suggestion diagnostics stay
  off); CodeMirror uses a lazy same-origin TypeScript service worker
  (`src/lib/editor/ts-worker.ts` over `ts-project.ts`, the real
  TypeScript language service against an in-memory host with bundled
  lib texts — no disk, network, or `eval`) for completions, hover,
  and syntax + semantic diagnostics. Relative `.js` specifiers
  resolve to `.ts` siblings in both. The plain-text fallback keeps
  plain editing, and worker failure in either engine degrades to
  editing without intelligence. Resource policy (same bounds in
  both engines): intelligence covers at most 64 JS/TS files of at
  most 256 KB each. In CodeMirror an oversized active file simply
  gets no TS completions, hover, or diagnostics while staying
  fully editable. In Monaco at most 64 JS/TS models are ever
  worker-visible: sibling models reconcile to the bounded
  snapshot on every sync, least-recently-used visited models are
  evicted beyond the budget (their text and caret survive in the
  controller drafts and the model is recreated on reopen; only
  the evicted file's Monaco undo history resets), and a JS/TS
  file over 256 KB is edited in a separate plain-text model at a
  distinct URI while its worker model is disposed — language
  switching alone would leave Monaco 0.58's synced worker mirror
  in place, so the model is truly replaced: the file stays
  editable (text and caret preserved, undo resets at the
  threshold crossing), cross-file imports of it stop resolving
  in both engines while oversized, and analysis returns when it
  shrinks back under the limit. Switching engines or palettes still
  preserves drafts, caret, and selection. (VaelJS `vael:*` symbol
  intelligence is not wired in: the installed vjs LSP only covers
  Vael-specific symbols, and bundling its type exports needs separate
  redistribution/performance review.)
  Go files (`.go`, e.g. the bundled `src/lib/notes.go` sample) get
  syntax-only editing in both engines — bundled local grammars only
  (`@codemirror/lang-go` in CodeMirror; Monaco's registered `go`
  language in Monaco), with tab indentation, `//` and `/* */` comments,
  bracket matching/closing, and the shared palette roles. The textarea
  fallback edits Go as plain text. There is no Go language service:
  no gopls, no diagnostics, completions beyond CodeMirror's bundled
  local-name/keyword data, and no Go code is ever run. `.go` files
  never enter the bounded JS/TS worker snapshot, so TS/JS intelligence
  bounds and behaviour are unchanged.
  Independent editor palettes (Personal settings → Editor palette,
  beside Appearance) restyle syntax, gutter, active line, selection,
  caret, and find-match in both engines the same way — see
  [Editor palettes](#editor-palettes-independent-of-the-app-themes)
  below.
- Shared offline schema intelligence for `config/workspace.json` and
  `config/workspace.yaml`: one bundled JSON Schema drives completions,
  hover descriptions, and diagnostics (syntax errors included) in both
  engines and both formats, with no network requests and no external
  schema references. Documents over 256 KB skip schema features and
  stay editable. Validation is debounced (300 ms); the YAML service
  reparses on every edit via monotonic document versions.
- Theme switching via the Appearance view (`/appearance`, also in
  Personal settings): the compact picker opener (palette icon plus the
  current theme name) opens a
  searchable, grouped chooser — System, then VaelJS (the four Jades),
  Bright (cobalt pair), Muted (silver and slate/crème pairs), Classic
  (amethyst pair), and Contrast (high-contrast pair). Rows show named
  canvas/surface/accent swatches, the mode, and a persistent check on the
  current theme, and are at least 44px tall. Selecting a row stages the
  choice; **Apply theme** commits it and **Cancel** (or dismissing the
  dialog) restores the previous theme untouched. Applying sets the shared
  `data-vael-theme`/`data-theme` attributes, persists the v2 preference,
  and changes attributes only, so editor/chat drafts, caret, and scroll are
  preserved. The picker is available from the header sign control, the
  Appearance view, and Personal settings — always the same one preference.
  The theme groups, labels, swatches, system fallback pair, storage keys,
  legacy-skin migration table, and before-paint startup mapping are all
  generated from the Rust theme registry (`picker-extended.json` imported
  from the themes crate) — never hand-listed in this app. Delivery follows
  the three-layer contract: the complete core generated token sheet
  (Layer 0, all 22 core themes plus the `system` fallback, ≤ 4096 bytes
  gzipped) and the additive pack sheet (30 extension themes, ≤ 4096 bytes
  gzipped alone, ≤ 8192 combined, inlined immediately after the core sheet
  and inheriting its fixed lines and fallbacks), plus the extended
  generated boot script, are inlined into the built HTML head by
  `src/hooks.server.ts` before first paint in both builds (the external
  `static/theme-prepaint.js` tag in `app.html` remains only as the hook's
  replacement anchor/fallback); each expressive theme's Layer 1 structure
  CSS (`src/lib/themes/<id>.css`) loads only when that theme is selected
  (`src/lib/theme-structure.ts`, race-proof, base layout kept on failure);
  Layer 2 art follows its data gates. The navigator keeps one stable DOM
  node and reading/tab order in every theme — right-side placement for
  St Patrick's and Pixel Chronicle is CSS visual order only. Forced-colors
  mode restores the plain layout and suppresses art/structure without
  discarding the stored preference. On first
  upgrade the generated prepaint and hydration resolve legacy v1 data
  through the same generated rules: a stored v2 choice always wins, then a
  high-contrast legacy theme, then the legacy skin's whole theme, then the
  legacy colour or `system` (the unavoidable visual change is the retired
  independent skin pairing itself).
- Appearance view (`/appearance`): the dedicated page for the whole-theme
  picker above (with a live preview for themes that ship scene art; art-free themes show no image block) and the independent editor palette picker (with its live
  sample). Density and motion stay in Personal settings. The selected tab/file states are
  real: tabs key on `aria-selected` (primary text, weight 600, a single square-ended 2px
  accent rule, never a shadow; inactive labels are `--vael-text-secondary` at full
  opacity), and the current file row carries a persistent 3px accent
  marker (space reserved on every row) on top of `aria-current`.
- Component pages (`/components` searchable index plus `/components/forms`,
  `/components/lists`, `/components/ai`, `/components/inputs`,
  `/components/validation`, `/components/feedback`,
  `/components/navigation`, `/components/charts`, `/components/calendar`, and
  `/components/data-grid`): bookmarkable
  working pages grouping the
  shared shadcn-svelte controls over sample notebook data, so every
  seasonal theme renders real controls in real states. All present
  the shared appearance picker bound to the shell (no separate skin
  controls and no page-local theme state), so switching theme mid-edit
  restyles the page with drafts, selection, and scroll intact, and later
  unified themes flow through the same picker. The persistent
  `ComponentsNav` in the components layout carries the sibling navigation
  between the pages in one fixed slot (the current page marked with
  `aria-current="page"`); it switches to a fixed-width picker based on
  its own container width when the eleven links no longer fit the
  available content width. The single Components header entry above marks them
  current and records the closed `components` view outcome. The index
  links the working Calendar page, the Sign-in demo, and the AI File Tree
  (to `/components/ai`, where the shared tree lives). Building this
  UI requires a full `pnpm install`: the chart (`layerchart`),
  resizable (`paneforge`), and toast (`svelte-sonner`) packages are
  devDependencies bundled at build time, so a production-only install
  cannot build it. **Forms** is a coherent editable notebook entry:
  labelled title/place inputs, a category select, a textarea, a filing
  radio group, a sharing switch whose effect is preview-only (the
  preview reads “Shared (preview only)” and Lists does not change),
  read-only and disabled reference fields, inline validation (with
  focus moving to the first invalid field),
  primary/secondary/destructive actions, a reset confirmation,
  a preview, and a working save that keeps only an in-page snapshot —
  sample input is never stored, logged, or sent, and makes no requests
  in either build. **Lists & dialogs** is the sample notebook index:
  real search, status tabs, a sortable and selectable table with
  avatar fallbacks and plain status text, a per-row dropdown (view,
  filing change, delete behind a destructive confirmation), a detail
  sheet repeating the filing toggle and delete so the actions stay
  reachable when the table scrolls horizontally on narrow screens (a
  right-edge fade cues the off-screen columns), filing feedback that
  clears when the search or status tab changes, an empty state with
  search/reset actions, and index reset. Destructive confirmations use
  the shared solid-danger pair (white on the theme danger colour
  darkened with black), measured at least 4.5:1 resting and on hover on
  every built-in theme.
  **AI elements** is a labelled local demo (“Local demo · no model
  connected”), not live chat: questions are answered on this page only,
  from the bundled sample files, with streamed answers (Stop keeps the
  revealed text), cited source lines, follow-up prompts, edit/regenerate,
  and clear behind confirmation. Its bundled-file panel is the shared
  workspace file tree over the sample paths: folders toggle, selecting
  a file previews its bundled text in place, and “Insert path” puts
  the path into the local question draft without sending anything
  (no disk access, and the path is never transmitted on its own).
  Prompts and drafts stay in the tab —
  nothing is sent anywhere, stored, or written to the activity log (the
  log records only the closed `components` view outcome). The single
  Components header entry (icon-only between `md` and `lg`
  so the top navigation never overflows at 768px) lands on the Components index, and
  each page links clearly to its siblings.
- Account menu (top-right, 44px trigger with a 32px portrait): a local
  profile is not an account — there is no actual authentication, nothing
  leaves the browser, and the separate `/sign-in` fictional demo (below)
  changes this profile not at all. **Profile** (dialog) edits the display name (applied on Save)
  and picks a portrait from the 28 approved portraits (19 party portraits
  plus 9 Viking portraits, all same-origin WebPs); portraits apply
  immediately, and Reset returns to the portrait deterministically
  assigned from the opaque stable local profile id (same id, same
  portrait, offline). Stored portrait choices from retired catalogs
  migrate to their successor portraits on load and persist as canonical
  ids on the next successful save; saved party choices are unchanged
  (see [Local avatar portraits](#local-avatar-portraits) below).
  **Global settings** (the cog at the foot of the side pane and in the
  Layouts pane) opens a separate app-wide sheet — decorative artwork
  on/off (gates theme scenes, holiday trim, header illustrations, and
  seasonal motion everywhere, on top of the data/forced-color gates)
  and status-bar visibility (hidden keeps screen-reader text) —
  persisted under its own browser-local key
  (`vaelstan:sample-workspace:app-settings:v1`), independent of
  profile, theme, and route. Personal settings and the read-only
  defaults preview stay in the account menu.
  **Personal settings** (sheet) covers appearance
  (the shared theme picker above), the editor palette (its own
  searchable picker with a live sample, see below), density
  (Comfortable/Compact — compact
  only tightens spacing on fine pointers; coarse-pointer targets stay at
  least 44px), and motion (system/reduced/allowed; reduced turns
  animation off, and allowed still respects the OS reduced-motion
  setting). The **application defaults preview** is a separate, read-only
  dialog labelled as a local preview only: it lists the sample defaults a
  new local profile starts from next to your personal settings, grants no
  administrator access or other permissions, and applies nowhere else.
  Settings persist in browser storage alongside editor saves; a storage
  failure is shown in the open dialog while the change keeps applying for
  the tab. Every change is attribute-only on the root element, so editor
  and chat drafts, caret, focus, and scroll are preserved.
- Expressive whole themes (the picker's Expressive group; one choice
  owns colour, structure, and artwork together — there is no independent
  skin pairing any more): Christmas (`winter-yuletide`), Halloween,
  St Patrick's, Easter (`spring-easter`), Storybook, Pixel Chronicle, and Fantasy Christmas,
  alongside the fifteen ordinary themes and `system` (plain full-bleed
  shell, no art). The three classic holidays (Christmas, Halloween,
  St Patrick's) carry localized trim spots instead of a panorama
  (`src/lib/holiday-trim.ts`, static SVGs under `static/skins-trim/`):
  a repeating nav-light strip under the masthead, a panel-top lip
  (snow / web / none), one character spot seated hands-over-the-rule at
  the end of the navigator panel header (vampire, leprechaun; Christmas
  elf peeks in the navigator sheet), sheet/card-edge spots (skeleton,
  mummy, yeti), a lower-right pocket figure only in empty navigator
  space (snowman, fiddle sheep), a snow cap on the Christmas sign, and
  an occasional flight crossing the reserved trim lane (rocket Santa
  with reindeer lead, bat, lucky coin) plus sparse masthead snow at
  Christmas. Flights and snow are opt-in: they require the personal
  motion setting to allow motion, no OS reduced-motion, and a visible
  tab, and their timers clean up on theme switch, unmount, and tab
  hide. Each trim theme's aggregate art stays within the 15 KiB gzip
  Layer 2 budget (measured in `tests/theme-art.test.ts`); spots never
  cover text, controls, or focus, and never repeat within a view.
  Christmas keeps its hanging Berkshire Swash sign, cranberry ribbon
  nav, wooden-framed fir panels with holly sprigs, parchment
  current-file tab, woven status strip, and candlelit paper Follow
  editor (`christmas-paper-follow`, in
  `src/lib/editor/follow-palettes.json`; an explicit editor palette
  still overrides it) — now in a single top row over the lights strip.
  Fantasy Christmas (`fantasy-christmas`) is a separate opt-in expressive theme — deep spruce and dark walnut surfaces with Cinzel Decorative display type, restrained antique brass, and cranberry active states — carrying four small transparent narrative WebPs (goblin snowblower duel, orc Santa gift parade, blizzard caster, healer cookie break; 13,130 bytes total) in single bounded slots, plus its own evergreen-lights strip, logo snow cap, and panel-top snow lip in the shared trim slots (scenes + trim + embedded CSS snow 14,976 gzip bytes, inside the same Layer 2 budget). It shares no art with classic Christmas, whose stored preference and trim kit are untouched. Easter (`spring-easter`) and Storybook are art-free: their former SVGs are retired with no replacements, their Layer 1 sheets carry no layout, wallpaper, costume, or novelty-type overrides, and they render in the ordinary shell from their Layer 0 tokens alone (the Appearance preview shows no image block and reserves no art space for them). Pixel Chronicle's former SVGs are also retired; it now carries one original 3:2 landscape WebP (512x341, 14,118 bytes) shown only contained in the navigator rail foot and the Appearance preview at intrinsic aspect — never as a header/content backdrop, banner, or wallpaper, and with the ordinary shell geometry and type applying unchanged. Identity for the remaining themed layouts lives in the controls, not artwork: each such theme's file marker has its own silhouette echoed at the editor toolbar joint and on the current route, so they stay distinguishable with art covered or gated off. Only the selected
  theme's art files are ever requested; all art is skipped entirely on
  Save-Data, `prefers-reduced-data`, and 2g/slow-2g connections, while
  structure and colours stay. Forced colors suppress through the same
  generated rules: a stored v2 choice always wins, then a
  high-contrast legacy theme, then the legacy skin's whole theme, then
  the legacy colour or `system` (the unavoidable visual change is the
  retired independent skin pairing itself).
- Appearance view (`/appearance`): the dedicated page for the whole-theme
  picker above (with a live preview for themes that ship scene art; art-free themes show no image block) and the independent editor palette picker (with its live
  sample). Density and motion stay in Personal settings. The selected tab/file states are
  real: tabs key on `aria-selected` (primary text, weight 600, a single square-ended 2px
  accent rule, never a shadow; inactive labels are `--vael-text-secondary` at full
  opacity), and the current file row carries a persistent 3px accent
  marker (space reserved on every row) on top of `aria-current`.
- Component pages (`/components` searchable index plus `/components/forms`,
  `/components/lists`, `/components/ai`, `/components/inputs`,
  `/components/validation`, `/components/feedback`,
  `/components/navigation`, `/components/charts`, `/components/calendar`, and
  `/components/data-grid`): bookmarkable
  working pages grouping the
  shared shadcn-svelte controls over sample notebook data, so every
  seasonal theme renders real controls in real states. All present
  the shared appearance picker bound to the shell (no separate skin
  controls and no page-local theme state), so switching theme mid-edit
  restyles the page with drafts, selection, and scroll intact, and later
  unified themes flow through the same picker. The persistent
  `ComponentsNav` in the components layout carries the sibling navigation
  between the pages in one fixed slot (the current page marked with
  `aria-current="page"`); it switches to a fixed-width picker based on
  its own container width when the eleven links no longer fit the
  available content width. The single Components header entry above marks them
  current and records the closed `components` view outcome. The index
  links the working Calendar page, the Sign-in demo, and the AI File Tree
  (to `/components/ai`, where the shared tree lives). Building this
  UI requires a full `pnpm install`: the chart (`layerchart`),
  resizable (`paneforge`), and toast (`svelte-sonner`) packages are
  devDependencies bundled at build time, so a production-only install
  cannot build it. **Forms** is a coherent editable notebook entry:
  labelled title/place inputs, a category select, a textarea, a filing
  radio group, a sharing switch whose effect is preview-only (the
  preview reads “Shared (preview only)” and Lists does not change),
  read-only and disabled reference fields, inline validation (with
  focus moving to the first invalid field),
  primary/secondary/destructive actions, a reset confirmation,
  a preview, and a working save that keeps only an in-page snapshot —
  sample input is never stored, logged, or sent, and makes no requests
  in either build. **Lists & dialogs** is the sample notebook index:
  real search, status tabs, a sortable and selectable table with
  avatar fallbacks and plain status text, a per-row dropdown (view,
  filing change, delete behind a destructive confirmation), a detail
  sheet repeating the filing toggle and delete so the actions stay
  reachable when the table scrolls horizontally on narrow screens (a
  right-edge fade cues the off-screen columns), filing feedback that
  clears when the search or status tab changes, an empty state with
  search/reset actions, and index reset. Destructive confirmations use
  the shared solid-danger pair (white on the theme danger colour
  darkened with black), measured at least 4.5:1 resting and on hover on
  every built-in theme.
  **AI elements** is a labelled local demo (“Local demo · no model
  connected”), not live chat: questions are answered on this page only,
  from the bundled sample files, with streamed answers (Stop keeps the
  revealed text), cited source lines, follow-up prompts, edit/regenerate,
  and clear behind confirmation. Its bundled-file panel is the shared
  workspace file tree over the sample paths: folders toggle, selecting
  a file previews its bundled text in place, and “Insert path” puts
  the path into the local question draft without sending anything
  (no disk access, and the path is never transmitted on its own).
  Prompts and drafts stay in the tab —
  nothing is sent anywhere, stored, or written to the activity log (the
  log records only the closed `components` view outcome). The single
  Components header entry (icon-only between `md` and `lg`
  so the top navigation never overflows at 768px) lands on the Components index, and
  each page links clearly to its siblings.
- Account menu (top-right, 44px trigger with a 32px portrait): a local
  profile is not an account — there is no actual authentication, nothing
  leaves the browser, and the separate `/sign-in` fictional demo (below)
  changes this profile not at all. **Profile** (dialog) edits the display name (applied on Save)
  and picks a portrait from the 28 approved portraits (19 party portraits
  plus 9 Viking portraits, all same-origin WebPs); portraits apply
  immediately, and Reset returns to the portrait deterministically
  assigned from the opaque stable local profile id (same id, same
  portrait, offline). Stored portrait choices from retired catalogs
  migrate to their successor portraits on load and persist as canonical
  ids on the next successful save; saved party choices are unchanged
  (see [Local avatar portraits](#local-avatar-portraits) below).
  **Personal settings** (sheet) covers appearance
  (the shared theme picker above), the editor palette (its own
  searchable picker with a live sample, see below), density
  (Comfortable/Compact — compact
  only tightens spacing on fine pointers; coarse-pointer targets stay at
  least 44px), and motion (system/reduced/allowed; reduced turns
  animation off, and allowed still respects the OS reduced-motion
  setting). The **application defaults preview** is a separate, read-only
  dialog labelled as a local preview only: it lists the sample defaults a
  new local profile starts from next to your personal settings, grants no
  administrator access or other permissions, and applies nowhere else.
  Settings persist in browser storage alongside editor saves; a storage
  failure is shown in the open dialog while the change keeps applying for
  the tab. Every change is attribute-only on the root element, so editor
  and chat drafts, caret, focus, and scroll are preserved.
- Expressive whole themes, in brief (the detailed description is the
  earlier Expressive bullet above): seven themes in the picker's
  Expressive group — Christmas (`winter-yuletide`), Halloween,
  St Patrick's, Easter (`spring-easter`), Storybook, Pixel Chronicle,
  and Fantasy Christmas — alongside the fifteen non-expressive themes
  and `system`. Christmas, Halloween, St Patrick's, and Fantasy
  Christmas carry localized trim spots instead of a panorama
  (`src/lib/holiday-trim.ts` and `src/lib/fantasy-scenes.ts`); Easter
  and Storybook are art-free (no scene files, no replacement art, no
  reserved art space), while Pixel Chronicle shows one bounded 3:2
  landscape WebP in the rail foot and Appearance preview only. Each expressive theme's Layer 1 structure lives in its
  own selected-only stylesheet (`src/lib/themes/<id>.css`, loaded only
  when that theme is selected via `src/lib/theme-structure.ts`; the
  base bundle carries none of it), keyed on
  `html[data-vael-theme='<id>']` over the shared `--vael-*` tokens.
  Only the selected theme's art files are requested, and all art
  (including embedded CSS artwork) is skipped on Save-Data,
  `prefers-reduced-data`, 2g/slow-2g connections, forced colors, and
  when the Global settings artwork switch is off, while structure and
  colours stay; forced colors also suppress the expressive structure
  without forgetting the stored theme. Switching themes preserves
  editor and chat drafts, caret, selection, and scroll. Budgets are
  enforced in `tests/theme-art.test.ts` and pass: Layer 2 art
  aggregates (gzip) measure Christmas trim 6,870 bytes, Halloween
  trim 3,812 bytes, St Patrick's trim 3,427 bytes,
  Easter/Storybook 0 bytes (art-free, retired SVGs deleted), Pixel
  Chronicle landscape 14,118 bytes, and Fantasy Christmas
  scenes+trim+embedded CSS snow 14,976 bytes, against the 15 KiB
  per-theme limit; each theme's selected-only Layer 1 CSS is within
  the 6 KiB gzip limit (Christmas, the richest, is 5,250 bytes).
- Logs view (`/logs`): in the server build, the full-height log dock
  tails the local server's opt-in application log
  stream when the server enables it (`VAELSTAN_OBS_ENABLED=1`, see
  `../vaelstan-server/README.md`) and says so plainly when it does
  not — controls are disabled, not placeholders. Lines are preformatted,
  selectable JetBrains Mono showing local time, severity, source, and
  the sanitized message/fields; server-styled segments (bold/truecolor)
  render as text with token colours for severity. Explicit gap markers
  appear where history was evicted, never a silent stitch. Follow
  autoscroll (scrolling up turns it off), Pause/Resume (replays missed
  entries on resume), a view-only text/severity filter, Clear view
  (view only — server history and resume point stay), and Copy plain
  text are all real controls. The **Capture level (server)** picker is
  scoped separately from the viewer filter: it changes what the server
  records (session-guarded), while the filter only changes this view.
  Leaving the view (Back, Escape inside the dock, or the Workspace link)
  stops the stream; navigating back resumes from the last sequence.
  In the static build this view instead shows **Browser-local activity**:
  a bounded (512-entry) log recorded from real actions in this browser —
  file saves/resets/opens, search jumps, theme, editor palette and engine
  changes, settings commits, finished chat turns (server build), and view
  navigation — with derived levels, a text filter, a level filter,
  Pause/Resume (freezes the shown entries), Follow, Copy, and a confirmed
  Clear that removes the stored log. Entries hold only the action and a
  closed outcome code: no file names, search text, prompts, display
  names, or settings values, ever. Editor and chat drafts are untouched
  either way.
- Diagnostics view (`/diagnostics`): in the server build, reads
  the local server's opt-in persisted metrics
  (`GET /api/observability/metrics`, behind
  `VAELSTAN_OBS_METRICS_ENABLED=1` plus an explicit
  `VAELSTAN_OBS_METRICS_DB`, see `../vaelstan-server/README.md`)
  and says so plainly when they are not enabled. A lightweight toolbar
  (range select: last hour / 6 hours / 24 hours / 7 days, Refresh,
  last-refreshed time) heads an aligned summary table (metric, attributes,
  unit, latest, in-range total) and per-kind sections: cumulative counters
  and gauges as time-series charts whose lines break at server restarts,
  histograms as bucket bars — each with its data table beside it as the
  accessible equivalent, and explicit “No data” states where a range holds
  no points (never a fabricated zero). These are local sample metrics
  stored by this server, labelled as not exported to OpenTelemetry.
  **Back** (or the Workspace link) returns to the editor with drafts
  untouched; all controls are 44px and tables scroll within their own
  container on narrow screens. In the static build there are no server
  metrics to show, so Diagnostics derives honest local counts instead:
  total and per-action/per-level activity counts, last activity time,
  unsaved-file count, and storage health as plain status — no tabs, no
  charts, and no fabricated series.
- Diagnostics dock (every route): the Activity button in the header opens a
  bottom sheet over the current page — no navigation, so editor/chat drafts
  and focus are untouched, and closing (button or Escape) returns focus to
  the trigger. It is compact by default (about 46vh on desktop, taller on
  narrow screens) with an Expand/Restore toggle for long output, secondary
  actions (full-page links, Refresh) collapsed into its More menu, and its
  Logs/Traces/Metrics/Errors tabs reuse the same panels as the full pages:
  in the server build the guarded log stream opens while the dock is open
  and pauses with its cursor intact when it closes, traces link log records
  by exact trace id only, and links jump to the full pages. In the static
  build the dock derives bounded local traces (one point-in-time operation
  per local activity entry — duration is not recorded locally), error rows,
  and counts from the real activity log, and the Logs tab adds a clearly
  labelled **example pipeline log**: a fixed set of representative lines
  rendered through the bounded SGR allowlist parser as text spans (OSC,
  links, and other controls stripped; cyan-family codes fall back to the
  default foreground), with text/level filters including Trace only, Follow,
  Pause, Copy plain text, Clear view, and Reset. The example is output-only
  — nothing runs and no command is sent — and the static build still makes
  no `/api/*` requests. A Ghostty WASM renderer remains an unadopted seam
  (`src/lib/logs/log-renderer.ts`) pending a browser proof.
- Chat view (`/chat`): both builds show the same working view — a compact
  conversation sidebar (New, select, rename, delete, and clear-all, each
  destructive action behind a confirmation; a sheet on narrow screens),
  a transcript, and a multiline composer (Enter sends, Shift+Enter adds a
  line, Stop while streaming). Messages always render as plain text;
  fenced code renders as a labelled block with a Copy button (no raw
  HTML). Drafts are kept per conversation in the shell-owned controller,
  so navigating away and back — or switching conversations — preserves
  them. Failures are shown where they happened (banner before streaming,
  inline after) and are retried only when the user clicks **Try again**:
  there are no automatic retries and a failed user message is never
  duplicated or replayed. In the **server build**, turns stream as
  same-origin SSE (`POST /api/chat/turns`) with secure random single-use
  turn ids, continuity via the server-issued id held in memory only, and
  Stop via AbortController; a provider error is never silently answered
  by the local demo. In the **static build**, `/chat` is a visibly
  labelled local demo (“Local demo · no model connected”): answers are
  built deterministically in the browser from the bundled sample files
  (the same engine as `/components/ai`) and the build makes no `/api/*`
  requests at all.
  - **History and privacy.** Before anything is written, the view asks
    whether to save history in this browser or keep the session private
    (per mode, synced across tabs — the choice is stored inside the
    same per-mode envelope as the counters below, so a transition and
    its revision commit atomically or not at all, and a failed commit
    fails closed locally without claiming to have saved); until a choice is made, nothing is
    stored. Saving uses one versioned localStorage key per mode
    (`server` and `local` histories never mix), bounded at 20
    conversations, 100 messages per conversation (oldest pairs dropped),
    8000 characters per message (longer messages are saved truncated and
    marked as such), and 512 KiB serialized per mode. Only local
    conversation/message ids, timestamps, titles, and message
    text/status are stored — never server conversation ids, turn ids,
    provider data, or credentials. A reply still streaming when the page
    reloads comes back marked **Interrupted** with its partial text
    kept. If storage is full or denied, the view says so and the
    conversation continues in memory. Choosing private stops new saves
    but does not erase previously saved conversations: the sidebar
    lists them as **Previously saved**, keeps them on disk until you
    delete them (including a **Delete saved history** action that works
    while private), and labels session-only conversations **This session
    only** — those are never backfilled when saving is re-enabled unless
    you explicitly save that conversation. Deleting or clearing a saved
    conversation removes its stored copy in every tab: every write runs
    as one locked read-check-write against a per-mode generation counter
    (advanced by deletions, clears, and privacy changes), so a stale tab
    re-merges against current storage and cannot resurrect cleared text
    however many deletions intervened — and deleting the conversation
    another tab is streaming stops and discards that reply with a
    visible conflict notice. If cross-tab locks are unavailable, or the
    saved envelope is corrupt, history fails closed to memory-only with
    an explanation instead of risking an unsafe write. A saved _server_
    transcript is not a live session:
    the server id is never persisted, so after a reload sending in it
    starts a new server conversation (in a new local conversation; the
    saved copy stays as-is) rather than resuming — and a local-demo
    conversation is never sent to the server.

### Keyboard shortcuts

Two chords are routed by the shell (capture phase, so both editor
engines and the textarea fallback behave identically), with platform
labels shown in the UI (`⌘` on macOS):

- **Command palette** — `Ctrl+Shift+P` / `Cmd+Shift+P`, or the header
  **Commands** button (which shows the chord as a hint and carries it
  as `aria-keyshortcuts`). It is the standard palette described in
  the root `README.md` (§ Command palette standard): grouped real
  routes (every primary destination, including Components: Lists &
  dialogs, and the key forms — Forms findable as “notebook entry”,
  Validation by the errors it shows), workspace files (opening one
  keeps every file's draft), and actions such as saving the current
  file, opening a diagnostics dock tab, the local **Profile** form
  and **Personal settings** (this browser only — a local profile, not
  an account), the read-only application-defaults preview, and
  **Global settings**. The sign-in entry is labelled “Sign-in demo —
  local fictional”. All 52 shared themes plus `System` are searchable
  below the common commands (grouped by picker group, current theme
  marked); choosing one commits **immediately** through the shell's
  one theme-change path with no navigation and drafts/focus intact —
  unlike the appearance picker, which stages a row until **Apply
  theme** (and **Cancel** discards). Arrow keys move, `Enter` runs
  only the highlighted command (typing only filters — no
  auto-submit), and `Escape` closes only the palette layer and
  returns focus to whatever opened it — including when it was opened
  over another dialog; dismissing the profile/personal-settings
  surfaces returns focus to the persistent account trigger, never to
  the removed menu item or palette row. Some browsers reserve the
  chord before the page sees it (Firefox opens a private window;
  DevTools owns it while DevTools has focus), which is why the
  visible button always works.
- **Save** — `Ctrl+S` / `Cmd+S` — saves only the active surface:
  an explicitly opted-in form (`data-vael-save-form`, submitted via
  `requestSubmit()` so its own validation, focus, and status run —
  the Forms entry, the Validation demo, and the calendar event form),
  the profile dialog's **Save name**, or, on the workspace route, the
  active editor file. It never submits chat/send or sign-in forms,
  never reaches a background editor or a hidden form behind a modal,
  and never runs a destructive action. Holding the chord down
  (key repeat) fires once, and keystrokes being composed by an IME
  are never treated as the chord. Where a handled chord has no
  eligible surface it is swallowed without acting, so the browser's
  own Save dialog does not appear; where the browser reserves the
  chord itself, the page cannot intercept it — use the on-screen
  Save buttons. Native `Tab` / `Shift+Tab` order is untouched.

### Sign-in demo (local fictional demo only)

The `/sign-in` route is a labelled local fictional demo, not
authentication, linked from the searchable Components catalogue (with no
header entry of its own). Reaching it changes nothing: no request is made,
nothing is stored, and the
browser-local profile, workspace files, and permissions are untouched —
the choice is not kept when the page reloads. There are no password,
email, token, or free-text inputs. The visitor picks one of four invented
accounts (Mara Venn, Tomas Rell, Inca Pell, and Joss Merri), pictured
through `avatarById` from the current 28-portrait catalog
(`party-sky-pirate`, `party-warrior`, `party-bard`, and `party-goblin`
respectively); an id missing from the catalog would drop its account
rather than render without artwork, and the tests pin that all four
resolve. Submitting with no selection reports the error inline and moves
focus to the account group; Joss Merri is unavailable in this demo and
fails recoverably so another account can be chosen. A successful
simulation says plainly that it was simulated on the page only, then
offers **Return to workspace** and **Choose a different account**. The
controls are the shared shadcn-svelte Button, RadioGroup, and Separator
primitives.

### Calendar demo (local sample only)

The `/components/calendar` route is a local sample page linked from the
Components catalogue. It carries the shared `ComponentPageHeader` — the
sibling navigation (including the Index return path to `/components`) and
the shell-bound theme picker, with no second nav row — and reaching it
connects to nothing. Its calendars
and events are synthetic sample data anchored to the day the page is
opened, held only in memory by the route — add, edit, and delete (behind a
confirmation) change that in-memory copy and are never fetched, stored, or
sent, and a reload restores the synthetic set. Five views are offered —
Day, Week, 2 Weeks, Month, and Agenda (14 days from the anchor) — with
prev/next stepping unified per view, a Sunday/Monday week-start choice,
per-calendar visibility switches, and keyboard date selection whose chosen
date is the date the **Add event** draft opens on (the page, the selection
line, and the Add dialog agree on it). Times are local wall-clock readings,
not instants: day arithmetic rebuilds calendar dates from components so it
stays exact across 23- and 25-hour days, but on a spring-forward day the
nonexistent local hour still occupies its place on the 24-hour timeline
and an event spanning the gap reads an hour longer than it elapsed, and on
a fall-back day the repeated local hour cannot be told apart (both map to
the same wall-clock segment) so an event spanning the repeat reads an hour
shorter; all-day events are unaffected because calendar dates always exist
exactly once. Controls are the shared shadcn-svelte primitives (tabs,
select, switch, dialog, sheet, alert dialog, buttons, inputs).

### Dashboard (local, browser-only)

The `/dashboard` route is a configurable start page independent of
`/layouts/overview`: a compact top bar (dashboard name left, **Edit
layout** and a **YAML** menu right, no hero) over an asymmetric
12-column grid — broad launcher shortcuts with Lucide icons, a narrow
notes/checklist column, a wide labelled sample activity chart with a
data table, a category breakdown donut, and the bundled workspace
files in navigator order (the `recent-files` kind; not a recency ranking).
Narrow screens stack the same widgets in reading order. Widgets come
from a typed registry (`src/lib/dashboard/registry.ts`) and can be
added through the shadcn-svelte chooser, configured in place, removed,
reordered (move buttons, arrow keys on the drag handle, or pointer
drag) and resized (4/6/8/12 width select). **Save** (or the shell-routed `Ctrl+S` while
editing — the dashboard opts in via `data-vael-save-scope` /
`data-vael-save-action` for the shell's capture-phase save routing,
which owns repeat/IME/modal behaviour) persists the editing copy; **Cancel** discards it. Storage is
browser-local only under the dedicated key
`vaelstan:dashboard:v1`, and the page says so.

YAML v1 is data only (see `src/lib/dashboard/README.md` for the full
contract: exact root keys, per-kind settings with defaults, 64 KiB /
nesting bounds, safe-link rules, canonical round-trip export via the
direct `yaml@2.8.3` dependency). Import previews and reports
path-addressed errors without touching the current or saved layout;
export writes stable-ordered YAML. Links are never prefetched or
followed on import — only explicit user navigation follows them. There
are no remote embeds, fetches, arbitrary scripts, secrets, backend
calls or VTS execution.

Integration: the route is wired into the shell — primary rail and
mobile sheet nav entries, the top-bar location label, and a command
palette route — with the title “Dashboard — Vaelstan”. Public
the surface stays browser-local and labelled as such.

### Admin Panel (local demo only)

The shipped `/admin` route (“Admin Panel — Vaelstan”) is the admin side
of the user-facing/admin usage split: the everyday surfaces stay under
Editor, Logs, Diagnostics, Chat, Dashboard, Components, Layouts, and
Appearance, while demo administration lives here. It is a labelled
**local demo only** — there is no real authentication and no server
authorization, nothing is sent to a server, and reaching it grants no
permissions anywhere else. Four tabs, all over browser-local state
under the dedicated key `vaelstan:admin:v1` (`src/lib/admin.ts`):

- **Overview & System Health**: operational summary cards (total/active
  users, administrators, audit entries) and a service health table
  (Theme Registry, Server API, Local Store, Diagnostics Dock) with
  status badges and quick links to `/logs` and `/diagnostics`.
- **Users & Roles (RBAC)**: a searchable/filterable demo user table
  (name, email, role Admin/Operator/Member/Viewer, status
  Active/Suspended) with inline role changes, a status switch, and an
  **Invite user** dialog that adds a user to local state only.
- **Policies & Defaults**: editable demo defaults (default theme ID,
  default density comfortable/compact, allow expressive themes, session
  timeout minutes, audit retention days) with **Save policies** and
  **Reset to defaults**, both persisted in `localStorage`.
- **Audit Log**: a searchable/filterable chronological log (timestamp,
  actor, action, target, outcome) that automatically records every user
  invite, role change, status toggle, and policy update or reset.

Integration mirrors the Dashboard route: primary rail and mobile sheet
nav entries (“Admin”), the top-bar location label “Admin Panel”, the
`admin` view outcome in the local activity log, and a command palette
route (“Admin Panel”, findable as admin/RBAC/users/roles/policies/audit
log). All controls are the shared shadcn-svelte primitives over
`--vael-*` tokens with straight 0px borders.

## Themes and components

Colours come from the shared Astra theme sheet, imported directly at
build time from `../vaelstan-themes/src/builtins/generated.css`
(no palette copy in this app). shadcn-svelte semantic tokens in
`src/app.css` are bound to the `--vael-*` tokens, and generic controls
(tabs, select, sheet, dialog, command, input-group, buttons, inputs, tables) are
real shadcn-svelte nova primitives from the CLI in
`src/lib/components/ui/` — including radio groups, switches, avatars,
dropdown menus, alert dialogs, collapsibles (the workspace file
tree's folder disclosures), and the PaneForge-backed resizable split
(`paneforge@^1.0.2`, the official shadcn-svelte Resizable wrapper),
exercised together across the component pages and the Layouts explorer.
The appearance picker (`ThemePicker.svelte`) is
built on the Dialog + Command primitives; keyboard users can search,
arrow through the list, and confirm with Enter, while Esc closes without
changing anything.

### Editor palettes (independent of the app themes)

The editor syntax colours are a separate, typed registry
(`src/lib/editor/palettes.json` with `src/lib/editor/theme.ts`),
independent of the 31-token application schema above: each preset
carries its own editor background, foreground, surface, gutter,
active-line, selection, caret, and find-match colours plus syntax
roles (property, string, number, literal, keyword, type, variable,
operator, punctuation, comment, error). **Personal settings →
Editor palette** (beside Appearance) is a searchable shadcn-svelte
Dialog + Command picker — the same primitives as the appearance
picker — with a live sample rendered from the exact tokens the
engines use (JSON and YAML lines on the active line, with a
selection and gutter), named swatches, 44px rows, and the
highlighted palette's attribution under the sample. **Follow
application** (the default) renders the app `--vael-*` colours in
both engines — except under Christmas, where Follow resolves to its
candlelit paper recipe (`christmas-paper-follow` in
`src/lib/editor/follow-palettes.json`) in both engines and the
textarea fallback; an explicit palette choice is never repainted by
it. A high-contrast app theme and forced-colors mode force the
application colours whatever palette is chosen (and suppress the
Christmas follow recipe), and the stored choice applies again once
the override lifts.

Switching palettes never remounts an editor: CodeMirror and the
textarea fallback read `--vael-editor-*` variables scoped to the
editor surface element (`data-vael-part="editor-surface"`, with
application-token fallbacks), and Monaco redefines its theme from
the shared registry. Drafts, caret, selection, focus, scroll,
undo history, the engine choice, and the app theme are all
preserved. Monaco still loads only on explicit choice with a fine
pointer — palettes add no load path on touch.

The fifteen presets are: **Originals** — Violet Oasis (original:
midnight violet ink, warm scarlet/coral, royal blue, gold strings;
created for this app from a publicly described mood only, with no
third-party theme file, name, or mapping copied) and the
GitHub-inspired Light Plus / Dark Plus (originals, not Primer or
GitHub themes and not affiliated with GitHub); **Dark adaptations**
— Tokyo Night, Monokai, Catppuccin Frappé, Catppuccin Mocha,
Dracula, GitHub Dark, VS Code Dark Modern, VS Code Dark+;
**Light adaptations** — Catppuccin Latte, GitHub Light, VS Code
Light Modern, VS Code Light+. Adaptations reuse MIT-licensed
upstream palettes only (no VSIX packages, no brand assets):
Tokyo Night (Copyright © 2018–present Enkia), Monokai and the
VS Code defaults (Copyright © 2015–present Microsoft
Corporation), Catppuccin (Copyright © 2021 Catppuccin), Dracula
(Copyright © 2016 Dracula Theme), and GitHub/Primer (Copyright
© 2020 Primer); each registry entry carries its notice and the
picker shows it. Every adapted colour is shifted out of the
banned cyan hue band and adjusted so all text tokens reach at
least 4.5:1 on the editor background, the active line, and the
selection colour — enforced by `tests/editor-palettes.test.ts`
(which also checks the HSL and OKLCH hue guards, find-match and
gutter contrast, and that the core JSON/YAML roles stay visibly
distinct). The palette JSON is runtime data, so it sits beside
the engines rather than in the generated application stylesheet;
no Rust theme files change.

### Shell hooks (`data-vael-part`)

Stable hooks on the app shell for whole-theme structure and other
presentational styling (anchors only — no behaviour hangs off them;
the effective theme is reported as `data-vael-theme`/`data-theme` on
`<html>`):

| Hook                            | Region                                                           |
| ------------------------------- | ---------------------------------------------------------------- |
| `shell`                         | Root app shell (canvas-level backdrop hook: `data-vael-artwork`) |
| `primary-nav`                   | Collapsible left navigation rail (icon rail when collapsed)      |
| `main-column`                   | Top bar + content + status column beside the rail                |
| `content`                       | Centre content row (workspace/view plus optional inspector)      |
| `workspace`                     | Workspace branch (navigator pane + editor)                       |
| `navigator-panel`               | Contextual folder pane beside the rail (workspace only)          |
| `work-panel`                    | Editor panel (dense surface, stays opaque)                       |
| `view-panel`                    | Route view panel (dense surface, stays opaque)                   |
| `details-inspector`             | Optional right details inspector (manual toggle, wide only)      |
| `command-trigger-slot`          | Reserved top-bar slot for the command palette trigger            |
| `location`                      | Top-bar current-view label (plus workspace file path)            |
| `layouts-switcher`              | Layouts view switcher in the top bar (desktop)                   |
| `app-header`                    | Header bar                                                       |
| `masthead`                      | Header sign/ribbon grid wrapper (contents in ordinary themes)    |
| `navigator`                     | Files/search navigator (one per rendered instance)               |
| `editor`                        | Editor toolbar + editing surface                                 |
| `editor-surface`                | Editing surface carrying the editor palette variables            |
| `editor-palette-trigger`        | Editor palette picker trigger in personal settings               |
| `editor-palette-dialog`         | Editor palette picker dialog                                     |
| `editor-palette-sample`         | Live editor palette sample (settings sheet and picker)           |
| `chat`                          | Chat view                                                        |
| `logs`                          | Logs view (server dock, or browser-local activity)               |
| `diagnostics`                   | Diagnostics view (server metrics, or derived local counts)       |
| `backend-mode`                  | Concise local-mode label in the status bar (full text in title)  |
| `status`                        | Status bar (caret line, local mode, save state)                  |
| `status-alert`                  | Storage/chat error alert (one per rendered alert)                |
| `appearance-dialog`             | Appearance picker dialog                                         |
| `account-trigger`               | Top-right 44px account menu trigger (32px avatar)                |
| `profile-dialog`                | Profile dialog (name and portrait)                               |
| `personal-settings`             | Personal settings sheet (theme/editor palette/density/motion)    |
| `application-defaults-dialog`   | Local application defaults preview dialog                        |
| `brand-sign`                    | Rail brand wordmark (hanging sign under Christmas)               |
| `theme-companion`               | Bounded companion illustration in the command slot (empty area)  |
| `theme-backdrop`                | Masthead panorama backdrop (selected expressive theme only)      |
| `theme-rail`                    | Navigator-foot companion close-up (selected theme only)          |
| `theme-panorama`                | Appearance preview panorama (selected theme only)                |
| `theme-hearth`                  | Companion close-up in the Appearance preview (wider screens)     |
| `theme-preview`                 | Appearance view theme preview card                               |
| `component-forms`               | Forms component page (`/components/forms`)                       |
| `component-lists`               | Lists & dialogs component page (`/components/lists`)             |
| `component-entry-sheet`         | Entry detail sheet on the Lists page                             |
| `component-delete-dialog`       | Destructive entry-deletion confirmation (Lists page)             |
| `component-reset-dialog`        | Index reset confirmation (Lists page)                            |
| `component-empty`               | Empty state for a filtered-out index (Lists page)                |
| `ai-elements`                   | AI elements demo page (`/components/ai`, local only)             |
| `sign-in`                       | Local fictional sign-in demo (`/sign-in`; no authentication)     |
| `sign-in-success`               | Simulated sign-in success view inside the sign-in demo           |
| `component-index`               | Searchable Components catalogue index (`/components`)            |
| `component-inputs`              | Inputs demo page (`/components/inputs`)                          |
| `component-validation`          | Validation demo page (`/components/validation`)                  |
| `component-feedback`            | Feedback demo page (`/components/feedback`)                      |
| `component-navigation`          | Navigation demo page (`/components/navigation`)                  |
| `component-charts`              | Charts demo page (`/components/charts`)                          |
| `component-calendar`            | Calendar demo page (`/components/calendar`, local sample only)   |
| `component-data-grid`           | Data grid demo page (`/components/data-grid`, local sample only) |
| `component-add-event-dialog`    | Add-event dialog on the Calendar page (in-memory draft)          |
| `component-event-sheet`         | Event detail/edit sheet on the Calendar page                     |
| `component-delete-event-dialog` | Delete-event confirmation on the Calendar page                   |

### Local avatar portraits

The 28 current portraits are same-origin WebP crops in
`static/avatars-party-v1/`, indexed by the curated
`src/lib/account/avatar-manifest.json` (schema v3; stable picker order:
the 19 party portraits first, then the 9 Viking portraits). They are
individual face-centred crops from supplied artwork sheets directed by
Astra (4x4, 2x2 goblin, and 3x3 Viking sheets, none of which ships);
`static/avatars-party-v1/NOTICE.txt` carries the provenance note named
in the profile dialog, including that no official or franchise
branding is claimed for the characters.

The earlier portrait packs are retired and no longer ship: the v2 SVG
pack formerly in `static/avatars-astra-v1/` and the legacy SVG pack
formerly in `static/avatars/` (MIT licensed — Copyright (c) 2026
Vaelhall contributors — whose license file retired with the pack) were
removed with the retirement, and no compatibility-only portrait assets
are kept for them. Deterministic assignment now draws from the whole
28-portrait catalog (stable hash of the opaque local id modulo 28), so
profiles without a saved override see a one-time change of
auto-assigned visual on this upgrade; the assignment is derived rather
than stored and is stable from this catalog onward. Saved party choices
keep their ids unchanged. A stored override from a retired catalog
migrates at the storage read boundary through the explicit successor
tables in `src/lib/account/avatars.ts` (`RETIRED_AVATAR_SUCCESSORS`,
with legacy pre-v2 ids chaining through their historical v2 slot
alias): migration is in memory on load, idempotent (it cannot loop),
and the next successful settings commit persists the canonical id
while unrelated preferences stay untouched; a failed save keeps the
migrated value for the tab and surfaces the storage error. Malformed
or unknown stored values clear to no override (the assigned portrait)
as before. An already-open older bundle may fail to load retired SVG
URLs (the avatar falls back to initials) and cannot read newly
persisted canonical ids, so it may clear such an override on a later
commit of its own; roll back by redeploying the previous build, which
restores the retired files and ids. The trigger loads only the current
portrait; the picker loads the set when the profile dialog opens.

Regenerate the shipped prepaint copy after changing themes:

```sh
cargo run --locked -- themes prepaint --all > ui/static/theme-prepaint.js
```
