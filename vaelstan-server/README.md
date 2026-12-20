# vaelstan-server

Loopback-only local coding chat sample backend for the `vaelstan`
reference app. It serves the built web UI (`ui/build`) and one chat endpoint
that streams assistant turns as normalized Server-Sent Events from a local
OpenCode CLI process the server owns end to end. Operators may also opt in
to local log streaming (`/api/observability/*`, off by default), which
tails a bounded ring of sanitized, server-generated application events to
the page over SSE, and — behind a second gate with an explicit database
path — to persisted application metrics in a local SQLite sample store
served at `/api/observability/metrics`. The same store also persists one
local trace per fresh chat turn and one correlated error row per failed
turn, read back at `/api/observability/traces` and `/api/observability/errors`.

**Status: runnable in this repo, verified offline.** The server boots on
`127.0.0.1`, serves static files, and streams turns against the offline fake
provider (`tests/fixtures/fake_provider.sh`) in the test suite and in a local
smoke run. **Live verification against a real OpenCode model turn is still
pending** — no live prompt has been sent through this backend yet, and the
OpenCode-mode notes below say exactly what remains to be exercised. Nothing
here is published (`publish = false`).

The crate builds directly on the published `laravel-rust 0.4.0` with default
features disabled. It uses no sibling Vaelx adapters (none is released
against 0.4.0) and no SQLx anywhere in the tree. Its only database is the
opt-in metrics store below, on the published `neotales-dbapi` +
`neotales-dbapi-sqlite` and `neotales-migration` + `neotales-migration-sqlite`
0.1.2 foundation crates (file-backed SQLite via rusqlite; see Local persisted
metrics for what that does and does not claim).

## Run it (fake provider, offline smoke)

```sh
mkdir -p /tmp/vaelstan-chat/scratch
VAELSTAN_CHAT_PROVIDER=fake \
VAELSTAN_CHAT_FAKE_BIN="$PWD/vaelstan-server/tests/fixtures/fake_provider.sh" \
VAELSTAN_CHAT_SCRATCH_DIR=/tmp/vaelstan-chat/scratch \
VAELSTAN_UI_DIR=ui/build \
cargo run --locked -p vaelstan-server
# then open http://127.0.0.1:8000/
```

Fake mode is for tests and this smoke run only. It requires an explicit
`VAELSTAN_CHAT_PROVIDER=fake`, refuses to start without
`VAELSTAN_CHAT_FAKE_BIN`, and prints a warning on stderr. There are no
fake responses in the default (OpenCode) configuration.

OpenCode mode (the real provider, pending live verification):

```sh
mkdir -p /tmp/vaelstan-chat/scratch
VAELSTAN_CHAT_SCRATCH_DIR=/tmp/vaelstan-chat/scratch \
VAELSTAN_UI_DIR=ui/build \
cargo run --locked -p vaelstan-server
```

The operator's existing OpenCode sign-in (managed by OpenCode itself) is
used as-is. This server never reads credentials and never accepts provider
configuration from the browser.

## Configuration (operator environment only)

All configuration is read once at startup from this process's environment.
Invalid or missing required values fail closed with exit code 2 and a
generic stderr message. The browser can set none of this.

| Variable | Default | Meaning |
|---|---|---|
| `VAELSTAN_CHAT_PORT` | `8000` | Loopback port. `SERVER_PORT` is honoured as a fallback. |
| `VAELSTAN_UI_DIR` | `ui/build` | Built UI directory; must contain `index.html`. Canonicalised at startup. |
| `VAELSTAN_CHAT_PROVIDER` | `opencode` | `opencode` or `fake` (tests only). |
| `VAELSTAN_CHAT_FAKE_BIN` | — (required for `fake`) | Path to the fake provider executable. |
| `VAELSTAN_OPENCODE_BIN` | `opencode` | OpenCode executable (path or `PATH` name). |
| `VAELSTAN_CHAT_SCRATCH_DIR` | — (required) | Existing directory under which per-conversation scratch working directories are created. Must not be `/` and must not contain the UI directory. |
| `VAELSTAN_CHAT_TURN_TIMEOUT_SECS` | `120` | Per-turn provider deadline, 1–600 seconds. |
| `VAELSTAN_OBS_ENABLED` | off | Opt-in local log streaming. `1`/`true`/`on`/`yes` enables; `0`/`false`/`off`/`no` (or unset) disables; anything else refuses startup. No token or secret is read for this — see Local log streaming. |
| `VAELSTAN_OBS_LEVEL` | `info` | Initial server capture level: `off`, `error`, `warn`, `info`, `debug`, or `trace` (`warning` accepted as `warn`). Invalid values refuse startup. Changeable at runtime through the session-guarded level route. |
| `VAELSTAN_OBS_METRICS_ENABLED` | off | Opt-in persisted metrics (see Local persisted metrics). Same boolean spellings as `VAELSTAN_OBS_ENABLED`; anything else refuses startup. Requires `VAELSTAN_OBS_ENABLED=1` (metrics ride the observability session guards) — enabling metrics alone refuses startup. |
| `VAELSTAN_OBS_METRICS_DB` | — (required when metrics on) | Explicit absolute path of the metrics SQLite file. The parent directory must exist; the file is created when absent. It must not be inside the served UI tree or be a directory. Never accepted from the browser and never logged. |
| `SERVER_HOST` | — | If set, must name a loopback address (`127.0.0.1`, `localhost`, `::1`); anything else refuses startup. The bind host is always forced to `127.0.0.1`. |

Fixed in code, never configurable: model `opencode-go/muse-ember-1.1` (no
fallback), agent `chat`, and every limit below.

## Client contract

### `POST /api/chat/turns`

One request per turn. Same-origin only from a page served by this server.

The `ui/` client may save a local transcript of this conversation in the
browser after asking the user first (bounded, per-mode localStorage; see
`ui/README.md` “History and privacy”). It never stores the `conversation`
id, turn ids, or provider data, so a saved transcript cannot resume a
server conversation after a reload — the next send starts a new one. The
static preview build makes no requests here at all and answers from its
labelled local demo instead.

Headers the client must send:

- `Content-Type: application/json`
- `Origin` — automatically sent by browsers on POST; must be exactly
  `http://127.0.0.1:<port>`, `http://localhost:<port>`, or
  `http://[::1]:<port>`. Missing or foreign origins are refused.
- `Host` — must be the same loopback authority including the bound port.
- On subsequent turns: the binding cookie (below), sent automatically by
  same-origin `fetch`.

Body (JSON object; unknown fields are rejected):

```json
{
  "conversation": "chat_0123456789abcdef0123456789abcdef",
  "turn_id": "7f3a2d1e-0000-4000-8000-000000000001",
  "text": "Explain this repository"
}
```

| Field | Required | Rules |
|---|---|---|
| `conversation` | No (first turn) | Opaque id issued by this server (`chat_` + 32 lowercase hex). Omit to start a new conversation; an explicit JSON `null` is exactly equivalent to omitting it (and only for this field). `""` is present-and-invalid, never coerced to absent. Provider session ids, model names, and tool settings are never accepted here — sending them is an unknown-field error (400). |
| `turn_id` | Yes | Client-chosen idempotency key: 1–128 chars from `[A-Za-z0-9._-]`. One `turn_id` is one attempt (see deduplication). `null`/non-string is a field error. |
| `text` | Yes | Prompt text, non-empty after trimming, at most 8000 bytes. Passed to the provider on stdin verbatim (trimming is only the emptiness test; leading/trailing whitespace is preserved), never via shell interpolation. `null`/non-string is a field error. |

Absence and wire rules, stated once: missing vs `null` differ per field
as tabled above (`conversation` is the only field where `null` ≡
omitted); nothing is coerced. Unknown keys are rejected per key, as are
duplicate keys (a duplicate is a field error, never last-wins). Malformed
JSON and trailing data after the JSON value are rejected with the same
`400` but no field details (see pre-stream errors).

### Success response: normalized SSE

`200` with `Content-Type: text/event-stream`. The client reads the body as a
stream (`fetch` + `ReadableStream`, or equivalent) and parses blocks
separated by blank lines; each block has an `event:` name and one `data:`
line containing a JSON object. Exactly one terminal event (`done` or
`error`) ends the turn, then the stream closes. There are no other event
types and no trailing sentinel event.

Every turn response (fresh or replayed) also carries `X-Trace-Id`:
the server-generated 32-hex trace id for the request, identical to the
`trace_id` in every event payload. Inbound `X-Trace-Id`/`traceparent`
request headers are never honoured or propagated — the trace correlates
only work this server did. Because the trace is stored inside the
replayed payloads, a duplicate replay is byte-identical *and* keeps the
original trace in its payloads and header.

First turn (no `conversation` sent): the new conversation id is in the
`X-Chat-Conversation` response header and in every event payload, and the
binding cookie is set:

```http
Set-Cookie: vaelstan-chat=<64 hex chars>; HttpOnly; SameSite=Strict; Path=/api/chat; Max-Age=3600
```

Store the conversation id from the header (or the first event) and send it
back on later turns. The cookie is scoped to `/api/chat`; do not read it
from script (it is `HttpOnly`) — the browser returns it automatically.

`delta` — one assistant text chunk. Provider text parts map 1:1, in order:

```text
event: delta
data: {"conversation":"chat_…","turn_id":"…","seq":1,"kind":"delta","trace_id":"<32 hex>","text":"Hello"}
```

`done` — the turn finished cleanly (provider exit 0 with output seen):

```text
event: done
data: {"conversation":"chat_…","turn_id":"…","seq":3,"kind":"done","trace_id":"<32 hex>"}
```

`error` — the turn failed after streaming had begun. `code` is stable;
`message` is generic and never contains provider output:

```text
event: error
data: {"conversation":"chat_…","turn_id":"…","seq":2,"kind":"error","trace_id":"<32 hex>","code":"timeout","message":"The request timed out."}
```

Payload fields: `conversation` (string), `turn_id` (string), `seq` (integer,
strictly increasing per turn starting at 1 across all event types),
`kind` (mirrors the SSE event name), `trace_id` (string; see above), plus
`text` on `delta` and `code`/`message` on `error`. Parse the JSON; do not
match on raw text. Note the two error shapes are related but not
identical: pre-stream errors nest `code`/`message`/`trace_id` under
`error` (below), while in-stream `error` events flatten the same fields
alongside `conversation`/`turn_id`/`seq`/`kind`. Both carry the same
stable codes; the channel (HTTP response vs SSE event) disambiguates.

### Cancellation

Abort the request (`AbortController.abort()`). The server observes the
disconnect, kills the provider child process, reaps it, marks the turn
cancelled, and releases the conversation for the next turn. A cancelled
turn is never replayed (below): continuing the conversation requires a
**new** `turn_id`. The server sends no `error` event for a client that has
already gone away.

### Deduplication (`turn_id` semantics)

The server never retries a provider call, and a `turn_id` is single-use
within a conversation:

- Same `turn_id` + same `text` after a **completed** turn → the stored
  events are replayed byte-identically (200 SSE). The provider does not run
  again. This is the safe retry path when a response was lost in transit
  after completion.
- Same `turn_id` + different `text` → `409 turn_id_reused`.
- Same `turn_id` after a failed/cancelled/timed-out turn →
  `409 turn_failed`. Use a fresh `turn_id` to make a new attempt; be aware
  the provider may have already recorded the earlier prompt in the session.
- A turn still in flight (same `turn_id`, or any turn in the same
  conversation) → `409 conversation_busy`.
- Rejections that happen **before** a turn is admitted (validation, origin,
  capacity — the JSON errors below) do not consume the `turn_id`; the same
  id may be reused after fixing the request.
- Retention is bounded: at most 32 turn records per conversation are kept
  for replay. Past that, the oldest completed/failed record is evicted
  (an in-flight record is never evicted). An evicted `turn_id` may then be
  reused as if new — with the same text it re-runs the provider, with
  different text it is accepted as a fresh turn, not `409 turn_id_reused`.

Retry semantics, per refusal:

- `429 too_many_active_turns` (with `Retry-After: 1`): wait at least the
  header value, then retry **with the same `turn_id`** (and, for a new
  conversation, still omitting `conversation` — the refusal created
  nothing to clean up).
- `503 conversation_limit` (with `Retry-After: 1`): same retry shape
  later; no conversation was created.
- `409 conversation_busy`: the same `turn_id` while its turn runs gets
  `409` again; after that turn completes, the same submit replays it.
- `409 turn_failed` / `turn_id_reused`: never retry that `turn_id` as-is;
  a genuinely new attempt needs a fresh `turn_id` (and the failure stays
  burned until the record is evicted, per the retention rule above).

### Pre-stream JSON errors

Anything refused before streaming starts is a JSON response, also for
`429`/`503`:

```json
{"error":{"code":"<stable code>","message":"<generic message>","trace_id":"<32 lowercase hex>","fields":{"<field>":["<generic message>"]}}}
```

`code` is stable and greppable — match on it (and the HTTP status),
never on `message`, which is generic and never echoes submitted values,
provider output, or filesystem paths. `trace_id` is generated by the
server per request and mirrored in the `X-Trace-Id` response header
(same rules as for streamed turns, above). `fields` appears **only** on
`400 invalid_request` validation failures and is omitted entirely
otherwise, so non-validation error bodies keep their original shape.

`fields` maps wire field names to generic messages (`"is required"`,
`"must be a string"`, `"unknown field"`, `"duplicate field"`,
`"must not be empty"`, length/charset rules). Unknown keys appear under
their own (typo'd) name; submitted *values* are never reflected. The map
is bounded (at most 16 fields, about 4 KiB; oversized or
control-containing names collapse to `_unknown`). Malformed JSON and
trailing data carry no `fields` (no field can be trusted); a non-object
JSON body reports the single field `_body`. Validation stays `400`
rather than the framework's `422` — that is a deliberate, documented
divergence to keep the shipped client contract unchanged.

| Status | Code | Meaning |
|---|---|---|
| 400 | `invalid_request` | Malformed JSON (no `fields`), unknown/duplicate fields, missing/wrong-typed fields, invalid `turn_id`, empty/oversized `text`, malformed `conversation` shape — each identifiable failure named in `fields`. Includes framework `TrustHosts` host-name rejections on `/api/*` (see framework exceptions). |
| 403 | `forbidden_origin` | `Host` is not the exact loopback authority (including port), or `Origin` is missing/foreign. |
| 403 | `conversation_forbidden` | Conversation exists but the binding cookie is missing or wrong. |
| 404 | `conversation_not_found` | Well-formed `conversation` id this server did not issue (or has evicted, including idle-TTL expiry — see limits). Unknown ids are never created on demand. |
| 404 | `not_found` | Unknown `/api/*` path. |
| 409 | `turn_id_reused` / `turn_failed` / `conversation_busy` | See deduplication above. |
| 413 | `payload_too_large` | Body over 32768 bytes (declared length or while reading), or over the framework's 2 MiB default (see framework exceptions) — same envelope either way. |
| 415 | `unsupported_media_type` | `Content-Type` is not `application/json`. |
| 429 | `too_many_active_turns` | Global in-flight cap (2) reached. `turn_id` not consumed, no conversation created; retry with the same `turn_id` after `Retry-After` seconds. |
| 500 | `provider_unavailable` | Server-side setup failed (e.g. scratch directory could not be prepared). Pre-stream use of this code; the same code also exists in-stream (below) — the channel distinguishes them. |
| 403 | `observability_forbidden` | Observability session cookie missing/expired on an `/api/observability/*` route (mint one via `POST /api/observability/session` first). |
| 429 | `too_many_tail_subscribers` | Four log tails already connected. `Retry-After: 1`; retry after a viewer disconnects. |
| 503 | `obs_disabled` | Log streaming is not enabled on this server (`VAELSTAN_OBS_ENABLED` off). Every observability route answers this, creating no state. |
| 503 | `metrics_disabled` | Log streaming is on but persisted metrics are not (`VAELSTAN_OBS_METRICS_ENABLED` off, or no store attached). Only `GET /api/observability/metrics` answers this; the log routes are unaffected. No database file is touched. |
| 503 | `metrics_unavailable` | The metrics database could not be read (generic message; the underlying sanitized database error is never echoed). |
| 404 | `trace_not_found` | Well-formed trace id this server did not record (or has pruned) on `GET /api/observability/traces/<trace_id>`. |
| 503 | `conversation_limit` | Conversation cap (32) reached. No conversation was created; retry after `Retry-After` seconds. |

#### Framework and static error exceptions

Three paths deliberately do **not** use the envelope above; they are
asserted in the test suite so the exceptions stay explicit:

1. **Framework errors on `/api/*` paths are rewritten into the envelope**
   (status preserved, fresh server trace generated): Laravel
   `TrustHosts` rejects a non-loopback host *name* with `400` before any
   handler runs, and the framework's default 2 MiB body limit rejects
   with `413` at its routing layer. Both surface as `400
   invalid_request` / `413 payload_too_large` in the shared shape.
2. **Framework errors elsewhere keep Laravel's default rendering** — an
   HTML error page with debug off (or `{"message": …}` JSON when the
   request expects JSON), with no envelope and no trace id. This covers
   e.g. a `TrustHosts` `400` on a static path. Unhandled panics and
   framework timeouts likewise keep the default rendering.
3. **Static UI misses are plain text**: a missing file with an extension
   or a traversal attempt is `404` with body exactly `Not found.` and
   `Content-Type: text/plain; charset=utf-8` (browsers, not API clients).
   Unknown `/api/*` paths never take this path — they are the JSON
   `404` above.

### In-stream error codes (`event: error`)

| Code | Meaning |
|---|---|
| `timeout` | Provider exceeded the per-turn deadline; the child was killed and reaped. |
| `provider_error` | Provider emitted an error event, or exited non-zero. Details are never forwarded. |
| `provider_unavailable` | Provider executable could not be started, or its stdin/stdout could not be used. (Same code as the pre-stream `500` for scratch preparation; the channel distinguishes them.) |
| `malformed_provider_output` | A provider line was not usable (bad JSON, wrong shape, invalid/conflicting session id), or a clean exit produced no output at all. |
| `output_too_large` | Accumulated assistant text exceeded 65536 bytes; the child was killed. |

### Static UI serving

`GET /` and `GET /{path}` serve the configured UI directory on the same
origin. Rules: path traversal is rejected (no file outside the UI tree is
servable, symlinks included); a missing file with an extension is a
plain-text `404` (`Not found.`, exception 3 above);
an unknown extensionless path falls back to `index.html` (SPA routing);
unknown `/api/*` paths are JSON `404`, never the SPA. `index.html` is
`Cache-Control: no-cache`; `_app/immutable/` assets are
`public, max-age=31536000, immutable`; everything else is
`public, max-age=3600`. `Host`/`Origin` checks apply here too.

### Limits (all fixed, all enforced server-side)

| Limit | Value |
|---|---|
| Request body | 32768 bytes |
| Prompt text | 8000 bytes, non-empty trimmed |
| `turn_id` | 1–128 chars `[A-Za-z0-9._-]` |
| Provider line | 1 MiB per NDJSON line |
| Assistant text per turn | 65536 bytes accumulated |
| Concurrent turns (global) | 2 |
| Concurrent turns (per conversation) | 1 |
| Conversations in memory | 32, idle TTL 3600 s (enforced on lookup: an expired id reads as `404 conversation_not_found` and is evicted, never revived; a conversation with a turn running is exempt while busy) |
| Turn records retained (replay) | 32 per conversation (oldest completed/failed evicted past that; an evicted `turn_id` may be reused as new — see deduplication) |
| Per-turn deadline | 120 s default (env 1–600) |
| Server connections | 64 (`SERVER_MAX_CONNECTIONS` equivalent, set in config) |

Bodies over the framework's own 2 MiB default limit are rejected by Laravel
before the handler runs; on `/api/*` that `413` is rewritten into the
shared envelope (exception 1 above). Everything at or under it is judged
by the handler's stricter 32768-byte cap above.

## Local log streaming (opt-in, stage 1)

With `VAELSTAN_OBS_ENABLED=1`, the server keeps a bounded in-memory
ring of **server-generated structured application events** and tails them
to the page over Server-Sent Events. This is deliberately not a process-log
tail: provider stderr, framework/process log output, prompts, headers,
conversation/turn ids, provider session ids, and secrets can never appear,
because the only records in existence are the ones application code emits
with static messages and allowlist-sanitized fields (chat turn
started/finished/failed/replayed with a stable `outcome` code, the
capture-level change record, and one boot sample-formatting record).
Field keys containing `secret`/`token`/`password`/`cookie`/`auth`/
`prompt`/`phone` (case-insensitive) are dropped entirely; string values
are control-stripped and truncated. Each record carries the
server-generated `trace_id` of its request when it has one, so a turn's
chat response and its log lines correlate without exposing any client id.

Access is local-only and fail-closed. There is no operator token to
provision or read. Every route requires the exact loopback `Host`; reads
require a valid Origin when one is sent, mutations require the exact
loopback `Origin`; and everything except minting requires the
server-issued session cookie below. When observability is disabled, all
four routes answer `503 obs_disabled` in the shared envelope.

| Route | Guard | Behaviour |
|---|---|---|
| `POST /api/observability/session` | Host + Origin | Strict empty JSON body `{}` (any key is a field error). Mints `vaelstan-obs` (`HttpOnly; SameSite=Strict; Path=/api/observability; Max-Age=3600`), stored server-side with expiry. Responds `{"ok":true}`. |
| `GET /api/observability/status` | Host (+Origin if sent) + session | `{enabled, boot_id, capture_level, ring:{capacity,bytes,max_bytes,oldest_seq,latest_seq,dropped}, subscribers, limits, metrics:{enabled}}`. `metrics.enabled` reports whether a persisted metrics store is attached; counts come from the metrics route. No query parameters accepted. |
| `GET /api/observability/logs/stream?after=<seq>` | Host (+Origin if sent) + session | SSE tail (below). `Last-Event-ID` takes precedence over `?after=` when both sent. |
| `POST /api/observability/level` | Host + Origin + session | Strict body `{"level":"debug"}`; responds `{"capture_level":"...","level":"..."}` and announces the change in-band. |

Two levels exist and are never conflated. The **capture level**
(server-side, above) gates which severities enter the ring; it starts at
`VAELSTAN_OBS_LEVEL` and changes live through the level route. The
**viewer filter** in the page (`ui/`) is display-only text/severity
filtering — it is never sent to the server and cannot affect capture.

Ring and replay semantics (fixed caps, all enforced server-side):

- Retention: at most **512 events and 256 KiB** of serialized records
  (whichever hits first) and **15 minutes** of age. Sequence numbers are
  per-boot, starting at 1; `boot_id` (32 hex) changes on restart, and the
  client resets its view when it changes.
- On connect the server sends `hello`
  (`{"kind":"hello","boot_id","oldest_seq","latest_seq","capture_level","dropped","subscribers"}`),
  then — when the client's `after` fell behind the retained window — a
  `gap` event (`{"kind":"gap","from","to","reason":"evicted"|"lagged"}`),
  then retained `log` records after `after`, then live records. Each
  `log` event carries `id: <seq>` and data
  `{"seq","ts_ms","level","target","message","fields","trace_id","segments","line"}`.
  A fresh client (`after=0`) replays everything retained and never sees a
  gap. Reconnect with the last seen `seq` to resume without duplicates.
- At most **4** live tails; the next connection is refused pre-stream with
  `429 too_many_tail_subscribers` and `Retry-After: 1`. Slow tails resync
  from the ring with an explicit `lagged` gap instead of buffering
  unboundedly or blocking producers. Disconnecting releases the slot.

Safe styling: `segments` is `[{"text","fg":"#RRGGBB"|null,"bold","dim","italic"}]`
parsed server-side from an allowlist (SGR bold/dim/italic, standard/bright
foregrounds, and truecolor foreground `38;2;r;g;b`). OSC/escape sequences,
cursor/erase forms, background and 256-color forms are stripped, C0
controls other than tab/newline are dropped (`\r` too), and a truecolor in
the banned HSL 165–205 band falls back to the default foreground. The page
re-validates segments and renders them as text nodes only (never HTML), so
the boot sample record shows the truecolor path without trusting it. The
plain `line` field (no escapes) backs copy-as-plain-text.
`message`/`fields` values above are the only content — there is no raw
ANSI, prompt, or header passthrough anywhere in the stream.

## Local persisted metrics (opt-in)

With `VAELSTAN_OBS_ENABLED=1`, `VAELSTAN_OBS_METRICS_ENABLED=1`,
and `VAELSTAN_OBS_METRICS_DB` set to an explicit absolute SQLite file
path, the server additionally records real, sanitized application events
into a bounded in-memory aggregator and flushes them to that file. Startup
fails closed (exit 2, generic message — the path is never echoed) when the
metrics gate is malformed, observability is off, the path is relative, its
parent directory does not exist, it falls inside the served UI tree, or the
database cannot be opened and migrated. When metrics are off (the default),
no database file is created and the route answers `503 metrics_disabled`
(above); when observability itself is off it answers `503 obs_disabled`
like every other observability route.

This is a **local sample store, not native OpenTelemetry**. There is no
OpenTelemetry SDK in the tree and no OTLP exporter or collector endpoint.
Since migration v2 the same store also holds local sample traces and
errors (next section) — still written by explicit instrumentation of the
chat path, never by an SDK, and never exported.
What is OpenTelemetry-shaped is the instrument semantics, declared per
series in every payload (`kind`, `temporality`, `unit`): counters are
cumulative totals, gauges are last values, and histograms are explicit-
bucket delta windows in milliseconds. The payload also states
`persistence: "sqlite_sample"` so no client has to guess the truth tier,
and the page says plainly that these metrics are not exported.

### Instruments (closed allowlist)

| Instrument | Kind | Temporality | Unit | Attributes |
|---|---|---|---|---|
| `chat.turns` | counter | cumulative | `1` | `outcome` ∈ `admitted`, `ok`, `provider_error`, `timeout`, `malformed_provider_output`, `output_too_large`, `provider_unavailable`, `cancelled` |
| `chat.turns.replayed` | counter | cumulative | `1` | none |
| `chat.turn.duration` | histogram | delta | `ms` | `outcome` ∈ the terminal codes above (no `admitted`) |
| `chat.active_turns` | gauge | — | `1` | none |
| `observability.log_subscribers` | gauge | — | `1` | none |

Admission is recorded when a fresh turn is admitted (`outcome=admitted`);
completion is the terminal outcome with the provider-run duration in the
histogram. A duplicate replay records only `chat.turns.replayed` (the
provider does not run, and no second admitted/ok is counted). Pre-admission
refusals (validation, capacity, busy) are not measurements. The two gauges
are sampled live at flush time (active turns including the current one at
event points; the read-time sample after turns finish reads the resting
count). Anything outside the allowlist — unknown instrument, attribute key
or value, missing required attribute, more than 6 attributes, a non-finite
or negative histogram/gauge value, a non-positive counter increment — is
dropped at the recorder and counted in `meta.dropped_measurements`, never
stored. Prompts, conversation/turn ids, provider session ids and output,
headers, and paths have no way into a measurement: attributes are stable
outcome codes only. Series cardinality is capped at **512 total and 64 per
instrument** in memory; past the cap, new series are dropped and counted.

Restart identity is explicit. Every point carries the `boot_id` of the
process that produced it (the same id the log tail reports). Cumulative
counters restart from zero on each boot — legitimate OTel behaviour made
visible, not hidden: the page labels points from earlier boots "previous
run", and window deltas are summed per boot segment (a segment whose boot
began inside the window baselines at 0; the first segment baselines at the
last same-boot point before the window). Series and points survive restart
in SQLite; the in-memory aggregator (and its dropped-measurement counters)
does not.

### Storage, flush, and retention

The schema is one checksummed migration (`metrics` module, fingerprint
`vaelstan/metrics/v1`, ledger `neotales_migrations`) applied
transactionally at open: `metric_series` (canonical attribute JSON is the
series identity under `UNIQUE (instrument, attrs_json)`, plus first/last
timestamps and last value) and append-only `metric_points` with an index on
`(series_id, observed_at_ms)`. Histogram points store the explicit bounds
`[5,10,25,50,100,250,500,1000,2500,5000]` ms, bucket counts aligned to those
bounds plus an implicit `+Inf` bucket, count, and sum for their delta
window `[start_at_ms, observed_at_ms]`. File-backed databases use the
provider's durable policy (WAL + `synchronous=FULL`, busy timeout 5 s, pool
of 2); the library also accepts `:memory:` for tests (single connection).

Recording never touches the database. A background flush (every 5 s once a
chat turn or metrics read has spawned it) and every metrics read write
pending points in one immediate transaction, including the retention
prune: points older than **7 days** (`604800000` ms) are deleted in bounded
batches, the stored-point cap of **100 000** is enforced oldest-first, and
series left with no points past the age bound are removed. A flush failure
before dispatch keeps the measurements pending for the next attempt
(counted in `meta.flush_errors`); a flush whose write/commit outcome is
unknown drops that batch rather than risking double-counted histogram
windows (counted in `meta.dropped_flush_batches`). Backups and pruning
beyond these caps are the operator's, as with any local SQLite file —
place `VAELSTAN_OBS_METRICS_DB` accordingly, outside the UI tree.

### Read API

`GET /api/observability/metrics?range=<range>` — Host (+Origin if sent) +
session, exactly like the other observability reads. `range` is the only
accepted query key (unknown keys and duplicates are field errors, like
every query here): `1h` (default is `24h` when omitted), `6h`, `24h`, `7d`;
anything else is a `400` field error naming `range`. The read first samples
the live gauges and flushes pending measurements, so it includes everything
recorded so far; that flush is internal persistence of already-recorded
values, not a client mutation. At most **5000 points** are returned per
read (`meta.truncated` says when the cap bit). A database read failure is a
generic `503 metrics_unavailable`.

Payload shape (per series: `instrument`, `kind`, `temporality`, `unit`,
`attrs`, `first_at_ms`, `last_at_ms`, `latest`, `points`, `window`):

```json
{
  "enabled": true, "persistence": "sqlite_sample", "boot_id": "<32 hex>",
  "generated_at_ms": 0, "range": "24h", "range_start_ms": 0, "range_end_ms": 0,
  "series": [{
    "instrument": "chat.turns", "kind": "counter", "temporality": "cumulative",
    "unit": "1", "attrs": {"outcome": "ok"}, "first_at_ms": 0, "last_at_ms": 0,
    "latest": {"start_at_ms": null, "observed_at_ms": 0, "boot_id": "<32 hex>",
               "value": 3.0, "bucket_bounds": null, "bucket_counts": null,
               "count": null, "sum": null},
    "points": [ ],
    "window": {"point_count": 1, "delta": 3.0, "count": null, "sum": null,
               "average_ms": null, "bucket_counts": null, "bucket_bounds": null}
  }],
  "meta": {"series_count": 1, "points_returned": 1, "truncated": false,
           "dropped_measurements": 0, "dropped_flush_batches": 0,
           "flush_errors": 0, "pending_series": 0},
  "limits": {"retention_ms": 604800000, "max_stored_points": 100000,
             "max_series": 512, "max_series_per_instrument": 64,
             "max_points_returned": 5000, "flush_interval_secs": 5,
             "histogram_bounds_ms": [5.0, 10.0, 25.0, 50.0, 100.0, 250.0,
                                      500.0, 1000.0, 2500.0, 5000.0]}
}
```

`window` is computed server-side: for counters, `delta` is the per-boot-
segment increase across the window (see restart identity above); for
histograms, summed `count`/`sum`/`bucket_counts` over the delta points in
the window plus `average_ms` (bucket-estimate percentiles are never
presented as exact). A series with no points in the window has
`points: []`, `window.point_count: 0`, and null totals — an explicit "no
data in this range", never a fabricated zero; a real zero (points present,
no increase) stays `0`. `latest` is the newest point overall regardless of
window, with its own boot and timestamp.

The page (`ui/`, header **Diagnostics** toggle) renders the same read on
its **Metrics** tab: a lightweight toolbar (range select, Refresh,
last-refreshed time), an aligned summary table (metric, attributes, unit,
latest, in-range total), per-kind sections with real time-series charts
(lines break at restarts) or histogram bars beside their data tables, and
plain disabled/empty states. The **Traces** and **Errors** tabs (next
section) share the header toolbar's Refresh. Closing it with **Back**
restores the editor with drafts untouched and focus on the toggle.

## Local persisted traces and errors (opt-in, same store)

Behind the same second gate as metrics (`VAELSTAN_OBS_ENABLED=1`,
`VAELSTAN_OBS_METRICS_ENABLED=1`, explicit
`VAELSTAN_OBS_METRICS_DB`), the server additionally persists one
**local sample trace per fresh chat turn** and one correlated **error
row per failed/cancelled turn** into the same SQLite file. Migration
**v2** (`create_trace_tables`, same module and fingerprint as v1) adds
`trace_spans` and `trace_errors`; the v1 SQL, tables, and checksum are
untouched, so a v1 database upgrades in place on the next open and keeps
every metric point (proven by seeding a v1-only file and reopening it).

What a trace is, exactly:

- The `trace_id` is the existing **server-generated** per-request id (the
  one in `X-Trace-Id`, the SSE payloads, and — for a replay — the stored
  original). An inbound `traceparent` or `x-trace-id` header is never
  honoured, adopted, or stored; it correlates nothing. Span ids are minted
  by the producer (16 lowercase hex).
- Two spans per fresh turn, written once at the terminal outcome: root
  `chat.turn` (`server`, start = producer start) and child
  `provider.run` (`client`, start = spawn attempt, parent = root), both
  ending at the outcome time, with computed `duration_ms`, `status_code`
  (`ok`/`error`), `status_code_detail` (the stable outcome code on error,
  `null` on ok), and the trace `outcome` (`ok`, `timeout`,
  `provider_error`, `malformed_provider_output`, `output_too_large`,
  `provider_unavailable`, `cancelled`). A duplicate replay never reaches
  the producer, so **replays record no spans** — and the queue is drained
  exactly once per flush, with span inserts `INSERT OR IGNORE` by primary
  key as a second guard, so a re-flush cannot duplicate a span row.
- Recording rides the metrics flush transaction: turns queue completed
  traces in a bounded in-memory queue (64) and the 5 s flush (or any
  metrics/traces/errors read, which flushes first) writes spans + error
  rows atomically with the metric points. An outcome-unknown flush drops
  the batch (counted in `meta.dropped_traces`) rather than risking
  duplicates; a pre-dispatch failure requeues. Invalid recorder inputs
  (bad id shapes, unknown outcome, inverted timestamps) are dropped and
  counted, never stored.
- Retention is bounded like metrics: the same **7-day** age bound plus
  stored-row caps (**20 000 spans, 5 000 errors**), pruned oldest-first
  in bounded batches inside the flush transaction.

Baggage is deliberately tiny and typed. The only member that can ever be
stored is `ui.area`, and only with one of three fixed enum values
(`chat`, `workspace`, `diagnostics`). The chat client sends
`baggage: ui.area=chat`; the server's boundary parser
(`parse_baggage_header`) keeps the member only when the whole header is
well-formed — at most 256 bytes and four members, `ui.area` present at
most once with an enum value, and **no other key allowed**. Any unknown
key, duplicate, malformed member, oversize header, or out-of-enum value
drops the *entire* header (no baggage recorded; the turn still runs).
The raw header is never persisted, logged, or returned; stored baggage
JSON is `{"ui.area":"<enum>"}` or `{}`. Read paths re-filter stored
baggage to the same approved member, so even a hand-edited database row
cannot surface an unapproved key.

Errors: one `trace_errors` row per non-`ok` terminal outcome, with the
stable `code` (the terminal outcome), the generic per-code `message`
(the chat API's provider messages; `cancelled` reads "The turn was
cancelled."), the route *template* `/api/chat/turns`, and the
correlating server trace/root-span ids. No conversation id, client
`turn_id`, provider session id, prompt, provider output, or header value
has a column to travel in — the read payloads are checked for exactly
those markers in the test suite.

### Read API (session-guarded, bounded, typed errors)

All three routes use the observability guards (loopback Host,
Origin-when-present, server-issued session) and the metrics store gate:
observability off → `503 obs_disabled`; store off → `503 metrics_disabled`;
database failure → `503 metrics_unavailable`. Every payload carries
`enabled`, `persistence: "sqlite_sample"`, the current `boot_id`,
`generated_at_ms`, a `meta` (`returned`, `dropped_traces`,
`pending_traces`), and the fixed `limits`. Each read flushes pending
traces first, so a just-finished turn is already visible.

- `GET /api/observability/traces?limit=<1..100>` — newest traces first
  (root-span summaries: trace id, boot, start/end/duration, outcome,
  status, span/error counts). `limit` defaults to 50; out-of-range,
  non-integer, duplicate, or unknown query keys are `400 invalid_request`
  field errors.
- `GET /api/observability/traces/<trace_id>` — one trace: approved
  `baggage`, `spans` in start order (root first; past spans carry offset
  and duration), and linked `errors`. A malformed id is a `400` field
  error naming `trace_id`; a well-formed id this server never recorded
  (or has pruned) is `404 trace_not_found`. No query parameters accepted.
- `GET /api/observability/errors?limit=<1..100>&trace_id=<32 hex>` —
  newest error rows first, optionally filtered to one trace. Same bounded
  `400` rules for `limit`/`trace_id`.

The page's **Traces** tab lists these rows as selectable 44 px targets;
selecting one shows a duration waterfall (bar per span over the trace
window, error spans in the danger token) beside the same data as a text
table (offset, duration, status per span), the approved baggage, and the
linked errors. The **Errors** tab lists rows newest-first; its trace
button switches to the Traces tab and opens the correlated detail. Empty
and disabled states are plain sentences — no panel renders invented data.

### Local sample traces vs a native OpenTelemetry SDK

These traces are **OTel-shaped local sample data**, not native telemetry:
no OpenTelemetry SDK is linked, there is no OTLP exporter, collector
endpoint, sampler, or propagator, and nothing leaves the machine. What is
shared with OpenTelemetry is the *shape* — trace/span ids, parent links,
names/kinds, start/end/duration, status + status detail, and baggage as
context — produced by explicit instrumentation at the one place that
knows the outcome (the turn producer's terminal paths). A native stage
would instead come from Laravel's `opentelemetry` feature (framework
spans exported over OTLP, with its own propagation rules for incoming
`traceparent`), which this sample deliberately does not enable: the
server's contract today is "we only correlate work we did, under ids we
minted". Until such a stage is built, gated, and verified fake-only like
this slice, the page and payloads say `sqlite_sample` and must not claim
native traces.

## How a turn runs (provider contract)

For each admitted turn the server spawns exactly one child — argument array,
no shell — in the conversation's scratch working directory:

```text
opencode run --standalone --format json \
  --model opencode-go/muse-ember-1.1 --agent chat \
  [--session <server-held session id>]
```

Verified against `opencode run --help` (OpenCode v2.5.1 on the reference
machine) and the CLI-commands documentation: `--continue/-c`, `--session/-s`,
`--model/-m`, `--agent`, `--format json|default`, `--standalone`, and the
absence of any stdin flag are all as documented there. The server never
passes `--continue` (that would continue the operator's most recent session),
never `--auto`, `--fork`, `--worktree`, or `--file`, and never a fallback
model. The prompt is written to the child's stdin (no positional message);
`opencode run` reads piped stdin as the message when no message argument is
given. **That last behaviour, and a full live turn end to end, are part of
the pending live verification** — see below.

Session mapping is server-owned: the first turn omits `--session`, the
server captures the provider session id from the first event that carries
one (validated as `ses_` + safe characters; a conflicting later id is
malformed output), stores it against the conversation, and passes it via
`--session` on later turns. The browser never sees or supplies it.

Provider NDJSON normalisation: `text` parts become `delta` events (a
top-level `text_delta`/`delta` variant is also tolerated); `step_start` and
`step_finish` are consumed for session capture/completion only; `tool_use`
events are dropped silently — tool names, inputs, and outputs never reach
the browser; `error` events become one generic `error` event. A turn
succeeds only on clean provider exit with text or a finish event seen;
anything else is one of the in-stream errors above. The server never
auto-retries.

stderr is drained continuously to a sink and discarded: never logged, never
forwarded (provider diagnostics can contain prompts or credentials), and
prompts are never logged anywhere.

## Isolation, and where it stops

- **Deny-all agent.** Each conversation working directory is seeded with
  `.opencode/agents/chat.md`: mode `primary`, one `*`/`*` deny permission
  rule. At startup (OpenCode mode only) the server runs
  `opencode debug agents` inside a probe scratch directory, reads the
  *merged* agent definition, and refuses to start unless `chat` is primary
  and the effective permission list ends in a catch-all deny with no
  later `allow`/`ask` rule. This checks the local OpenCode configuration
  actually resolves deny-all (last-matching-rule-wins) instead of assuming
  the file alone guarantees it. Startup runs no prompt.
- **Scratch working directory.** One per conversation, under the operator's
  scratch root. A failure to prepare it is reported on stderr as the I/O
  error *kind* plus the request trace id only — never the path, the
  prompt, or the raw error text. The directory is also used as the child cwd so OpenCode project discovery finds
  the seeded agent. This is working-directory isolation, not an operating
  system sandbox: the child still runs as the same user, OpenCode still
  merges global configuration, and permissions are policy enforced by
  OpenCode — which is precisely why the startup verification exists and
  why the containment claim is "deny-all tools under a verified merged
  policy", nothing stronger.
- **Loopback only.** The listener binds `127.0.0.1` (forced, regardless of
  environment), Laravel's `TrustHosts` trusts only loopback host names,
  and handlers re-check the exact `Host` authority (including port) and
  `Origin`. Framework debug pages are forced off.
- **Browser binding.** Conversations are bound to the `HttpOnly`,
  `SameSite=Strict` cookie issued at creation; another browser presenting
  the conversation id without that cookie is refused.
- **Process lifecycle.** Timeouts and provider errors kill (`SIGKILL` via
  `start_kill`) and reap the child with a bounded wait; client disconnect
  drops the producer, and `kill_on_drop` kills the child. Known caveat:
  killing is aimed at the direct child. A `--standalone` OpenCode server
  is a separate process tree; in the worst case a grandchild can outlive
  a force-killed parent. Process-group termination is **not** implemented
  — treat a wedged standalone server as an operator cleanup item.
- **Inheritance.** The child inherits the server process environment (that
  is how OpenCode finds its own sign-in and configuration). Do not run
  this server with unrelated secrets in its environment.
- **State lifetime.** Conversations, provider session mappings, and replay
  records live in memory only. Restarting forgets them; the provider-side
  sessions become unreachable orphans. One local user's sample, not a
  multi-tenant service.

## Fake provider (tests and smoke only)

`tests/fixtures/fake_provider.sh` speaks the same NDJSON protocol, takes
`[--session <id>]`, reads the prompt from stdin, and keeps per-session
counters in its working directory so continuity/isolation are observable in
the reply text (`reply session=ses_fake_N count=M`). Prompt markers:
`__sleep__` (emit one delta, record pid, sleep — for cancel/timeout tests),
`__malformed__` (emit a non-JSON line), `__error__` (emit an error event
carrying a secret-looking string that must never reach the browser, exit 3).

## Live verification — explicitly pending

Verified so far: workspace tests (in-process, fake provider), a loopback
smoke run with the fake provider (stream, continuity, replay, evil origin),
the opt-in metrics slice end to end against the fake provider (recording,
SQLite flush/reopen across boots, retention prune, and the metrics page in
a real browser at wide, narrow, and high-contrast sizes — no live prompt),
the opt-in traces/errors slice likewise (v1→v2 upgrade, replay recording
no spans, baggage wholesale-drop, timeout outcome, correlated errors, and
the diagnostics tabs in a real browser at wide and narrow sizes),
OpenCode-mode startup (deny-all verification passed on the reference
machine; static serving; evil origin refused before any provider call),
and fail-closed startup cases (missing scratch, non-loopback `SERVER_HOST`,
fake mode without a binary, missing UI directory — all exit 2).

Still pending, requiring an operator-approved live run (none has been sent):

1. One real turn end to end: prompt via stdin reaches the pinned
   `opencode-go/muse-ember-1.1` model under agent `chat`, deltas stream,
   `done` terminates, and the reply is a plain-text answer with no tool use.
2. Continuity: a second turn continues the same server-held session.
3. Cancellation against the real CLI (abort mid-turn kills the process).
4. Behaviour of `--standalone` startup latency within the turn deadline.

Until (1)–(4) are run and recorded, treat OpenCode-mode turns as
unverified. The fake-provider results above do not claim otherwise.

## Tests and gates

```sh
rustup run 1.100.0 cargo test --workspace --locked
rustup run 1.100.0 cargo fmt --all -- --check
rustup run 1.100.0 cargo clippy --workspace --locked --all-targets -- -D warnings
```

Integration tests (`tests/chat_http.rs`) cover: SSE stream shape, session
continuity and cross-conversation isolation, duplicate replay without
re-running the provider (byte-identical, original trace stable in
payloads and header), field-level validation errors without value
echoing, `null`≡omitted vs `""`-invalid absence semantics, framework
`400`/`413` envelope rewriting for `/api/*` plus the documented static
exceptions, idle-TTL expiry on lookup, capacity refusals leaving no
leaked conversation (`429`/`503` with `Retry-After`), turn-record
eviction freeing a `turn_id`, `turn_id` conflicts and burned failed ids,
malformed provider output, provider-error non-leakage, disallowed
`Host`/`Origin`, unknown-field and oversized-body rejection, cookie
binding, static serving/traversal/SPA fallback, busy-turn conflicts,
timeout kill, and cancellation (producer drop) killing and reaping the
provider process. Unit tests (each naming its permitted category in a
module comment) cover the NDJSON parser, the deny-all merge check, the
host/origin/percent-decoding matrices, the typed body validator and its
bounds, and the conversation idle-clock invariants. The separate
`tests/observability_http.rs` suite covers disabled-by-default refusals,
session minting guards, replay/resume without duplicates, explicit gaps
past the ring, the four-subscriber cap, capture-level changes (including
the in-band control record), and that genuine turn events are structured,
sanitized, and trace-correlated without leaking prompt/session/secret
markers. The separate `tests/metrics_http.rs` suite covers the disabled
states (`metrics_disabled`/`obs_disabled`, no database file created),
loopback/session guards and bounded range validation, a fake-turn
roundtrip (admitted/terminal/replayed counters, delta histogram, gauges,
no prompt/secret/id leakage), explicit no-data reads, file-backed reopen
under a new boot id with per-boot window deltas, and the retention prune.
The separate `tests/traces_http.rs` suite covers the same disabled/guard
states for traces and errors, bounded typed query validation (including
malformed vs unknown trace ids), a fake-turn roundtrip proving
server-minted correlation (inbound `traceparent`/`x-trace-id` never
adopted), span pairs with durations and approved baggage, wholesale
baggage drop on unapproved members, correlated error rows with generic
messages and no prompt/secret/id leakage, replay recording no new spans,
a timeout outcome, and file-backed reopen under a new boot id. Unit tests
in `metrics.rs` additionally cover the baggage parser branches, recorder
validation, the trace prune, and a seeded v1-only database upgrading in
place.
