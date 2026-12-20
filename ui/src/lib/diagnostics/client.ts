/**
 * Client for the opt-in local trace/error store
 * (`GET /api/observability/traces`, `.../traces/<id>`, `.../errors`).
 *
 * These are the same session-guarded, bounded reads as metrics: the page
 * mints the server-issued observability session first, then reads. Payloads
 * are validated defensively here — trace/span ids must have the server
 * shape, span names/kinds/statuses and error codes must be in their closed
 * sets, and baggage is reduced to the one approved member (`ui.area` with
 * an enum value) before anything reaches the DOM, so a corrupted payload
 * degrades to dropped rows instead of rendering unapproved data.
 */

/** Approved baggage values for the only propagated member, `ui.area`. */
export const UI_AREA_VALUES = ['chat', 'workspace', 'diagnostics'] as const;

/** One trace row: root-span timing/outcome plus stored row counts. */
export interface TraceSummary {
	traceId: string;
	bootId: string;
	startAtMs: number;
	endAtMs: number;
	durationMs: number;
	outcome: string;
	statusCode: string;
	spanCount: number;
	errorCount: number;
}

/** One stored span with its (already approved-only) baggage. */
export interface SpanView {
	spanId: string;
	parentSpanId: string | null;
	name: string;
	kind: string;
	startAtMs: number;
	endAtMs: number;
	durationMs: number;
	statusCode: string;
	statusCodeDetail: string | null;
	outcome: string;
	baggage: Record<string, string>;
}

/** One stored turn error row, correlated by trace/span id. */
export interface StoredError {
	id: number;
	atMs: number;
	bootId: string;
	code: string;
	message: string;
	route: string;
	traceId: string;
	spanId: string;
}

/** Per-read counters from the server. */
export interface TracesMeta {
	returned: number;
	droppedTraces: number;
	pendingTraces: number;
}

/** Fixed server caps echoed with every trace payload. */
export interface TraceLimits {
	retentionMs: number;
	maxStoredSpans: number;
	maxStoredErrors: number;
	maxTracesReturned: number;
	maxErrorsReturned: number;
	maxPendingTraces: number;
}

/** Traces-list payload, normalized for the page. */
export interface TracesPayload {
	enabled: boolean;
	persistence: string;
	bootId: string;
	generatedAtMs: number;
	traces: TraceSummary[];
	meta: TracesMeta;
	limits: TraceLimits;
}

/** One trace in full: approved baggage, spans in order, linked errors. */
export interface TraceDetail {
	enabled: boolean;
	persistence: string;
	bootId: string;
	generatedAtMs: number;
	traceId: string;
	baggage: Record<string, string>;
	spans: SpanView[];
	errors: StoredError[];
	meta: TracesMeta;
	limits: TraceLimits;
}

/** Errors-list payload, normalized for the page. */
export interface ErrorsPayload {
	enabled: boolean;
	persistence: string;
	bootId: string;
	generatedAtMs: number;
	errors: StoredError[];
	meta: TracesMeta;
	limits: TraceLimits;
}

/** A failure from a diagnostics route, with the server's stable code. */
export class DiagnosticsApiError extends Error {
	readonly code: string;

	constructor(code: string, message: string) {
		super(message);
		this.name = 'DiagnosticsApiError';
		this.code = code;
	}
}

const TRACE_ID_RE = /^[0-9a-f]{32}$/;
const SPAN_ID_RE = /^[0-9a-f]{16}$/;
const SPAN_NAMES = new Set(['chat.turn', 'provider.run']);
const SPAN_KINDS = new Set(['server', 'client']);
const SPAN_STATUSES = new Set(['ok', 'error']);
const ERROR_CODES = new Set([
	'provider_error',
	'timeout',
	'malformed_provider_output',
	'output_too_large',
	'provider_unavailable',
	'cancelled'
]);
const TERMINAL_OUTCOMES = new Set(['ok', ...ERROR_CODES]);

/** Whether `value` has the server trace-id shape (32 lowercase hex). */
export function isTraceId(value: unknown): value is string {
	return typeof value === 'string' && TRACE_ID_RE.test(value);
}

function isSpanId(value: unknown): value is string {
	return typeof value === 'string' && SPAN_ID_RE.test(value);
}

function finiteNumber(value: unknown): number | null {
	return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function nonNegativeInt(value: unknown): number {
	const number = finiteNumber(value);
	return number === null || number < 0 ? 0 : Math.floor(number);
}

function stringOrEmpty(value: unknown): string {
	return typeof value === 'string' ? value : '';
}

/**
 * Reduces a raw baggage object to the approved member only: `ui.area` with
 * one of {@link UI_AREA_VALUES}. Anything else is dropped here, so the
 * panels can render the result without re-checking.
 */
export function approvedBaggage(input: unknown): Record<string, string> {
	if (input === null || typeof input !== 'object' || Array.isArray(input)) return {};
	const area = (input as Record<string, unknown>)['ui.area'];
	if (typeof area === 'string' && (UI_AREA_VALUES as readonly string[]).includes(area)) {
		return { 'ui.area': area };
	}
	return {};
}

function parseMeta(input: unknown): TracesMeta {
	const raw = input !== null && typeof input === 'object' ? (input as Record<string, unknown>) : {};
	return {
		returned: nonNegativeInt(raw.returned),
		droppedTraces: nonNegativeInt(raw.dropped_traces),
		pendingTraces: nonNegativeInt(raw.pending_traces)
	};
}

function parseLimits(input: unknown): TraceLimits {
	const raw = input !== null && typeof input === 'object' ? (input as Record<string, unknown>) : {};
	return {
		retentionMs: finiteNumber(raw.retention_ms) ?? 0,
		maxStoredSpans: finiteNumber(raw.max_stored_spans) ?? 0,
		maxStoredErrors: finiteNumber(raw.max_stored_errors) ?? 0,
		maxTracesReturned: nonNegativeInt(raw.max_traces_returned),
		maxErrorsReturned: nonNegativeInt(raw.max_errors_returned),
		maxPendingTraces: nonNegativeInt(raw.max_pending_traces)
	};
}

function parseSummary(input: unknown): TraceSummary | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	if (!isTraceId(raw.trace_id)) return null;
	return {
		traceId: raw.trace_id,
		bootId: stringOrEmpty(raw.boot_id),
		startAtMs: finiteNumber(raw.start_at_ms) ?? 0,
		endAtMs: finiteNumber(raw.end_at_ms) ?? 0,
		durationMs: finiteNumber(raw.duration_ms) ?? 0,
		outcome: stringOrEmpty(raw.outcome),
		statusCode: stringOrEmpty(raw.status_code),
		spanCount: nonNegativeInt(raw.span_count),
		errorCount: nonNegativeInt(raw.error_count)
	};
}

function parseSpan(input: unknown): SpanView | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	if (!isSpanId(raw.span_id)) return null;
	if (
		raw.parent_span_id !== null &&
		raw.parent_span_id !== undefined &&
		!isSpanId(raw.parent_span_id)
	) {
		return null;
	}
	if (typeof raw.name !== 'string' || !SPAN_NAMES.has(raw.name)) return null;
	if (typeof raw.kind !== 'string' || !SPAN_KINDS.has(raw.kind)) return null;
	if (typeof raw.status_code !== 'string' || !SPAN_STATUSES.has(raw.status_code)) return null;
	if (typeof raw.outcome !== 'string' || !TERMINAL_OUTCOMES.has(raw.outcome)) return null;
	return {
		spanId: raw.span_id,
		parentSpanId: isSpanId(raw.parent_span_id) ? raw.parent_span_id : null,
		name: raw.name,
		kind: raw.kind,
		startAtMs: finiteNumber(raw.start_at_ms) ?? 0,
		endAtMs: finiteNumber(raw.end_at_ms) ?? 0,
		durationMs: finiteNumber(raw.duration_ms) ?? 0,
		statusCode: raw.status_code,
		statusCodeDetail: typeof raw.status_code_detail === 'string' ? raw.status_code_detail : null,
		outcome: raw.outcome,
		baggage: approvedBaggage(raw.baggage)
	};
}

function parseStoredError(input: unknown): StoredError | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	if (typeof raw.code !== 'string' || !ERROR_CODES.has(raw.code)) return null;
	if (!isTraceId(raw.trace_id) || !isSpanId(raw.span_id)) return null;
	return {
		id: nonNegativeInt(raw.id),
		atMs: finiteNumber(raw.at_ms) ?? 0,
		bootId: stringOrEmpty(raw.boot_id),
		code: raw.code,
		message: stringOrEmpty(raw.message),
		route: stringOrEmpty(raw.route),
		traceId: raw.trace_id,
		spanId: raw.span_id
	};
}

function parseArray<T>(input: unknown, parse: (entry: unknown) => T | null): T[] {
	if (!Array.isArray(input)) return [];
	const out: T[] = [];
	for (const entry of input) {
		const parsed = parse(entry);
		if (parsed !== null) out.push(parsed);
	}
	return out;
}

function basePayload(raw: Record<string, unknown>): {
	enabled: boolean;
	persistence: string;
	bootId: string;
	generatedAtMs: number;
} {
	return {
		enabled: raw.enabled === true,
		persistence: typeof raw.persistence === 'string' ? raw.persistence : '',
		bootId: stringOrEmpty(raw.boot_id),
		generatedAtMs: finiteNumber(raw.generated_at_ms) ?? 0
	};
}

/** Normalizes a traces-list payload; malformed rows are dropped. */
export function parseTracesPayload(input: unknown): TracesPayload | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	return {
		...basePayload(raw),
		traces: parseArray(raw.traces, parseSummary),
		meta: parseMeta(raw.meta),
		limits: parseLimits(raw.limits)
	};
}

/** Normalizes a trace-detail payload; malformed spans/errors are dropped. */
export function parseTraceDetail(input: unknown): TraceDetail | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	if (!isTraceId(raw.trace_id)) return null;
	return {
		...basePayload(raw),
		traceId: raw.trace_id,
		baggage: approvedBaggage(raw.baggage),
		spans: parseArray(raw.spans, parseSpan),
		errors: parseArray(raw.errors, parseStoredError),
		meta: parseMeta(raw.meta),
		limits: parseLimits(raw.limits)
	};
}

/** Normalizes an errors-list payload; malformed rows are dropped. */
export function parseErrorsPayload(input: unknown): ErrorsPayload | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	return {
		...basePayload(raw),
		errors: parseArray(raw.errors, parseStoredError),
		meta: parseMeta(raw.meta),
		limits: parseLimits(raw.limits)
	};
}

/** Maps a pre-stream JSON error body onto a DiagnosticsApiError. */
async function diagnosticsError(response: Response): Promise<DiagnosticsApiError> {
	try {
		const body: unknown = await response.json();
		if (body !== null && typeof body === 'object' && 'error' in body) {
			const error = (body as { error: unknown }).error;
			if (error !== null && typeof error === 'object') {
				const code = (error as { code?: unknown }).code;
				const message = (error as { message?: unknown }).message;
				if (typeof code === 'string' && typeof message === 'string') {
					return new DiagnosticsApiError(code, message);
				}
			}
		}
	} catch {
		// Non-JSON error body: fall through to the status-based message.
	}
	return new DiagnosticsApiError(
		'http_error',
		response.status === 404
			? 'The local server was not found at this origin (status 404). Start `vaelstan-server` and serve this build through it, or use the static preview build.'
			: `The local server responded with status ${response.status}.`
	);
}

function isAbortError(error: unknown): boolean {
	return (
		typeof error === 'object' &&
		error !== null &&
		(error as { name?: unknown }).name === 'AbortError'
	);
}

async function fetchJson(
	path: string,
	fetchFn: typeof fetch,
	unreachableMessage: string
): Promise<unknown> {
	let response: Response;
	try {
		response = await fetchFn(path, {
			credentials: 'same-origin',
			headers: { Accept: 'application/json' }
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new DiagnosticsApiError('unreachable', unreachableMessage);
	}
	if (!response.ok) throw await diagnosticsError(response);
	try {
		return await response.json();
	} catch {
		throw new DiagnosticsApiError(
			'malformed_payload',
			'The diagnostics response was not valid JSON.'
		);
	}
}

/** Fetches the newest traces (the session cookie must already exist). */
export async function fetchTraces(
	limit = 50,
	fetchFn: typeof fetch = fetch
): Promise<TracesPayload> {
	const body = await fetchJson(
		`/api/observability/traces?limit=${limit}`,
		fetchFn,
		'The local diagnostics server is not reachable. Is `vaelstan-server` running?'
	);
	const payload = parseTracesPayload(body);
	if (payload === null) {
		throw new DiagnosticsApiError('malformed_payload', 'The traces response was not understood.');
	}
	return payload;
}

/** Fetches one trace in full by its server-generated id. */
export async function fetchTraceDetail(
	traceId: string,
	fetchFn: typeof fetch = fetch
): Promise<TraceDetail> {
	const body = await fetchJson(
		`/api/observability/traces/${encodeURIComponent(traceId)}`,
		fetchFn,
		'The local diagnostics server is not reachable. Is `vaelstan-server` running?'
	);
	const payload = parseTraceDetail(body);
	if (payload === null) {
		throw new DiagnosticsApiError('malformed_payload', 'The trace response was not understood.');
	}
	return payload;
}

/** Fetches the newest recorded turn errors. */
export async function fetchErrors(
	limit = 50,
	fetchFn: typeof fetch = fetch
): Promise<ErrorsPayload> {
	const body = await fetchJson(
		`/api/observability/errors?limit=${limit}`,
		fetchFn,
		'The local diagnostics server is not reachable. Is `vaelstan-server` running?'
	);
	const payload = parseErrorsPayload(body);
	if (payload === null) {
		throw new DiagnosticsApiError('malformed_payload', 'The errors response was not understood.');
	}
	return payload;
}

/** Short label for a trace/span id (first 8 hex chars); the full id stays in `title`. */
export function shortId(id: string): string {
	return id === '' ? '—' : id.slice(0, 8);
}

/**
 * Formats a duration in milliseconds: whole milliseconds under a second,
 * seconds (two decimals, trimmed) at or above it. Invalid input is an em
 * dash, never a fabricated zero.
 */
export function formatDurationMs(durationMs: number): string {
	if (!Number.isFinite(durationMs) || durationMs < 0) return '—';
	if (durationMs < 1_000) return `${Math.round(durationMs)} ms`;
	return `${Number((durationMs / 1_000).toFixed(2))} s`;
}

export interface SpanBar {
	span: SpanView;
	/** Offset from the trace window start, in ms. */
	offsetMs: number;
	/** Bar left edge as a percentage of the trace window. */
	leftPct: number;
	/** Bar width as a percentage of the trace window (at least 1%). */
	widthPct: number;
}

/**
 * Scales spans into waterfall bars over the trace window
 * `[min start, max end]`. Input order is preserved (the server returns
 * root first); a zero-length window collapses every bar to a 1% tick at
 * the left edge rather than dividing by zero.
 */
export function spanBars(spans: SpanView[]): SpanBar[] {
	if (spans.length === 0) return [];
	const minStart = Math.min(...spans.map((span) => span.startAtMs));
	const maxEnd = Math.max(...spans.map((span) => span.endAtMs));
	const windowMs = maxEnd - minStart;
	return spans.map((span) => {
		const offsetMs = Math.max(0, span.startAtMs - minStart);
		if (windowMs <= 0) return { span, offsetMs, leftPct: 0, widthPct: 1 };
		const leftPct = (offsetMs / windowMs) * 100;
		const widthPct = Math.min(100 - leftPct, Math.max(1, (span.durationMs / windowMs) * 100));
		return { span, offsetMs, leftPct, widthPct };
	});
}
