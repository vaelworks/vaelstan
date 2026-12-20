# Configurable dashboard — YAML v1 contract

Status: implemented, integrated, and signed off (shell nav, location
label, and command palette entry wired in the assembled tree; see
`ui/README.md`).

The dashboard (`/dashboard`) is a local, browser-only surface in the
Dashy/Glance/Homarr tradition: premade widgets placed on a 12-column
grid, editable in place, importable/exportable as one YAML document.
It is independent of `/layouts/overview`; it appears in the primary
rail, mobile sheet, top-bar location label, and command palette.

## Document shape (data only)

Root keys are exactly `version`, `title`, `widgets`:

- `version` — the number `1`. Any other version is rejected.
- `title` — dashboard title, 1–80 characters, shown in the top bar.
- `widgets` — ordered list, 0–32 widgets, in reading order.

Each widget has exactly `id`, `kind`, `width`, `title`, plus optional
`settings`:

- `id` — unique, matching `^[a-z][a-z0-9-]{0,47}$`.
- `kind` — one of `launcher`, `checklist`, `area-chart`, `donut-chart`,
  `notes`, `recent-files`.
- `width` — `4`, `6`, `8` or `12` (of 12 columns on wide screens; all
  widgets stack in reading order on narrow screens).
- `title` — 1–80 characters.
- `settings` — optional; omitted settings take the defaults below.
  Unknown keys inside `settings` are rejected per kind.

Per-kind settings (explicit keys and defaults):

| Kind           | Settings                                                                                                                                           | Default when omitted                                                                   |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| `launcher`     | `links`: 0–24 of `{label (≤40), url, icon}`; `icon` ∈ `home,message,calendar,chart,sliders,grid,folder,file,list,check,note,link` (default `link`) | Six internal shortcuts (Workspace, Chat, Appearance, Components, Layouts, Diagnostics) |
| `checklist`    | `items`: 0–32 of `{text (≤120), done}`                                                                                                             | Three starter items, all unchecked                                                     |
| `notes`        | `text` ≤ 2000 characters                                                                                                                           | Empty                                                                                  |
| `recent-files` | `limit`: integer 1–12                                                                                                                              | `6`                                                                                    |
| `area-chart`   | no keys (`settings` omitted or `{}`)                                                                                                               | —                                                                                      |
| `donut-chart`  | no keys (`settings` omitted or `{}`)                                                                                                               | —                                                                                      |

Example (chart and recent-files widgets need no `settings`):

```yaml
version: 1
title: Home
widgets:
  - id: launch
    kind: launcher
    width: 8
    title: Launch
  - id: activity
    kind: area-chart
    width: 8
    title: Activity
  - id: today
    kind: checklist
    width: 4
    title: Today
```

## Bounds and rejections

- Document ≤ 64 KiB UTF-8; parsed nesting depth ≤ 8.
- Exactly one YAML document; duplicate keys are errors. Nesting is
  rejected during an iterative walk, before any recursive conversion,
  so deeply nested input within the byte cap returns an error instead
  of overflowing the stack.
- Tags, anchors, aliases and `<<` merge keys are rejected anywhere in
  the document.
- Unknown keys or kinds, unknown versions, duplicate widget ids,
  out-of-range widths/limits and over-length strings are rejected with
  path-addressed errors (for example `widgets[2].settings.limit`).
- Validation collects errors; a rejected import never changes the
  current or saved dashboard.

## Links

A launcher `url` must be either a known internal route (`/`, `/chat`,
`/logs`, `/diagnostics`, `/appearance`, `/sign-in`, `/dashboard`,
`/components`, `/layouts`, or one level below `components`/`layouts`),
or an absolute `https:` URL with a valid host and no credentials.
Duplicate launcher links are allowed; entries render by position.
Other schemes, protocol-relative URLs, backslashes and unknown internal
paths are rejected.

Import and preview perform **no** rendering requests, prefetching or
navigation: a link is followed only when the user activates it. There
are no remote embeds, fetches, arbitrary scripts, secrets, backend
calls or VTS execution, and no third-party dashboard format is claimed.

## Canonical export and round-trip

Export writes keys in stable order (`version`, `title`, `widgets`;
per widget `id`, `kind`, `width`, `title`, `settings`; `settings` omitted
for the two chart kinds). `parse(export(config))` returns the same
normalised config. The byte cap is enforced on the canonical form at
every acceptance point (import, save, load): a schema-valid config
whose canonical YAML would exceed 64 KiB (for example many multibyte
notes, or a compact flow-style document that normalization expands)
is refused at import — before preview/apply — and never persisted,
preserving prior data. Parsing uses the direct dependency
`yaml@2.8.3` (eemeli/yaml, MIT) — the already-transitive parser of
`yaml-language-server`, now explicit; verified license and bundle
footprint are recorded in the dashboard tests.

## Editing and persistence

`Edit layout` starts a session on a copy of the saved dashboard;
`Save` (or `Ctrl+S` during the session) persists it, `Cancel` discards
the copy. Widgets can be added from the typed registry chooser,
configured, removed, reordered (buttons and pointer drag) and resized
(width select). Reset restores the default layout behind a confirmation.

Persistence is browser-local only, under the dedicated key
`vaelstan:dashboard:v1`. The page says so explicitly. A failed
write (quota/unavailable storage) preserves the previously saved
layout and reports the error; a failed import preserves both the
current view and the saved layout.

## Widget data

Workspace-files and the charts read the same bundled sample files as
the rest of the web slice (`projectEntries`), in navigator order — the
`recent-files` kind shows the first `limit` of them in that
deterministic order (it is not a recency ranking; no timestamps are
read). Chart counts reflect the current browser-local drafts of those
files, and are labelled as sample data with text equivalents (data
table for the area chart, legend list for the donut). No live metrics
are invented.
