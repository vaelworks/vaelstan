/**
 * Client for the opt-in local log stream (`/api/observability/*`).
 *
 * The dock first mints a server-issued session cookie (same-origin POST,
 * no token exists to send), then reads status and the SSE tail with
 * `fetch` + `ReadableStream` — never `EventSource`, so the session cookie
 * and reconnect policy stay deliberate. Segments arriving from the server
 * are re-validated here before rendering: only `#RRGGBB` foregrounds
 * outside the banned cyan/teal/sky hue band (HSL 165–205), bold/dim/italic
 * flags, and plain text survive, and rendering uses text nodes only.
 */

/** Server-side capture levels (what the server records). */
export type CaptureLevel = 'off' | 'error' | 'warn' | 'info' | 'debug' | 'trace';

/** Viewer-side minimum level (display only; never sent as capture). */
export type ViewerLevel = 'all' | 'error' | 'warn' | 'info' | 'debug' | 'trace';

/** Severity ranks for the viewer filter. */
export const LEVEL_RANK: Record<Exclude<ViewerLevel, 'all'>, number> = {
	error: 1,
	warn: 2,
	info: 3,
	debug: 4,
	trace: 5
};

/** One sanitized styled segment of a log message. */
export interface LogSegment {
	text: string;
	fg: string | null;
	bold: boolean;
	dim: boolean;
	italic: boolean;
}

/** One structured log record from the server. */
export interface LogRecord {
	seq: number;
	tsMs: number;
	level: Exclude<CaptureLevel, 'off'>;
	target: string;
	message: string;
	fields: Record<string, string | number | boolean>;
	traceId: string | null;
	segments: LogSegment[];
	line: string;
}

/** Events on the log stream. */
export type LogStreamEvent =
	| {
			kind: 'hello';
			bootId: string;
			oldestSeq: number;
			latestSeq: number;
			captureLevel: CaptureLevel;
			dropped: number;
	  }
	| { kind: 'log'; record: LogRecord }
	| { kind: 'gap'; from: number; to: number; reason: string };

/** A failure from an observability route, with the server's stable code. */
export class LogsApiError extends Error {
	readonly code: string;
	readonly retryAfterMs?: number;
	/** HTTP status behind the failure, when the server sent one. */
	readonly status?: number;

	constructor(code: string, message: string, retryAfterMs?: number, status?: number) {
		super(message);
		this.name = 'LogsApiError';
		this.code = code;
		this.retryAfterMs = retryAfterMs;
		this.status = status;
	}
}

/**
 * Message for a 404 from an observability route, JSON envelope or not:
 * the backend is absent at this origin (static host, wrong artifact),
 * which is terminal — retrying can never mint a session into existence.
 */
export const BACKEND_NOT_FOUND_MESSAGE =
	'The local server was not found at this origin (status 404). Start `vaelstan-server` and serve this build through it, or use the static preview build.';

const CAPTURE_LEVELS = new Set<string>(['off', 'error', 'warn', 'info', 'debug', 'trace']);
const RECORD_LEVELS = new Set<string>(['error', 'warn', 'info', 'debug', 'trace']);

/**
 * Whether a `#RRGGBB` color falls in the banned HSL 165–205 band
 * (zero cyan/teal/sky). Duplicated from the server sanitizer on purpose:
 * a hostile or buggy segment must not reach an inline style unchecked.
 */
export function isBannedHueHex(hex: string): boolean {
	const match = /^#([0-9a-f]{6})$/i.exec(hex);
	if (!match) return false;
	const value = parseInt(match[1], 16);
	const r = ((value >> 16) & 0xff) / 255;
	const g = ((value >> 8) & 0xff) / 255;
	const b = (value & 0xff) / 255;
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	const delta = max - min;
	if (delta === 0) return false;
	let hue: number;
	if (max === r) hue = (60 * ((g - b) / delta) + 360) % 360;
	else if (max === g) hue = 60 * ((b - r) / delta) + 120;
	else hue = 60 * ((r - g) / delta) + 240;
	return hue >= 165 && hue <= 205;
}

/** Strips ANSI escape sequences and C0 controls (except tab/newline). */
export function stripTerminalControls(text: string): string {
	return text
		.replace(/\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)/g, '')
		.replace(/\u001b\[[0-9;:]*[A-Za-z@`~]/g, '')
		.replace(/\u001b[^[\]]/g, '')
		.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, '');
}

/**
 * Re-validates server segments for rendering: caps the count, strips
 * terminal controls from text, and replaces any malformed or banned-hue
 * foreground with the default. Accepts unknown input so a malformed
 * payload degrades to plain text instead of throwing.
 */
export function sanitizeLogSegments(input: unknown): LogSegment[] {
	if (!Array.isArray(input)) return [];
	const segments: LogSegment[] = [];
	for (const raw of input) {
		if (segments.length >= 32) break;
		if (raw === null || typeof raw !== 'object') continue;
		const item = raw as Record<string, unknown>;
		const text = stripTerminalControls(typeof item.text === 'string' ? item.text : '');
		if (text === '') continue;
		const fg =
			typeof item.fg === 'string' && /^#[0-9a-f]{6}$/i.test(item.fg) && !isBannedHueHex(item.fg)
				? item.fg.toLowerCase()
				: null;
		segments.push({
			text,
			fg,
			bold: item.bold === true,
			dim: item.dim === true,
			italic: item.italic === true
		});
	}
	return segments;
}

/**
 * Inline style for one sanitized segment. Segments reach here only
 * after `sanitizeLogSegments` / the SGR allowlist parser, and render
 * as text in a `<span>` — never as raw HTML.
 */
export function logSegmentStyle(segment: LogSegment): string {
	const parts: string[] = [];
	if (segment.fg) parts.push(`color:${segment.fg}`);
	if (segment.bold) parts.push('font-weight:700');
	if (segment.italic) parts.push('font-style:italic');
	if (segment.dim) parts.push('opacity:0.75');
	return parts.join(';');
}

/** Local `HH:MM:SS.mmm` for a record timestamp (empty when invalid). */
export function formatLogTime(tsMs: number): string {
	if (!Number.isFinite(tsMs) || tsMs < 0) return '';
	const date = new Date(tsMs);
	const pad = (n: number, width = 2) => String(n).padStart(width, '0');
	return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

/**
 * Plain-text rendering of one record (for copy). Prefers the server's
 * control-free `line`; falls back to a locally built line.
 */
export function plainLogLine(record: LogRecord): string {
	const serverLine = stripTerminalControls(record.line ?? '');
	if (serverLine.trim() !== '') return serverLine;
	const fields = Object.entries(record.fields)
		.map(([key, value]) => ` ${key}=${String(value)}`)
		.join('');
	const trace = record.traceId ? ` trace_id=${record.traceId}` : '';
	return `${record.tsMs} ${record.level.toUpperCase()} ${record.target} ${record.message}${fields}${trace}`;
}

/**
 * Incremental SSE parser for the log stream. Feed decoded text in any
 * chunking; complete `hello`/`log`/`gap` events come back parsed.
 * Malformed payloads degrade to no event rather than throwing mid-tail.
 */
export class LogSseParser {
	#buffer = '';

	feed(text: string): LogStreamEvent[] {
		this.#buffer += text;
		const events: LogStreamEvent[] = [];
		for (;;) {
			const block = this.#takeBlock();
			if (block === null) break;
			const parsed = parseLogBlock(block);
			if (parsed !== null) events.push(parsed);
		}
		return events;
	}

	#takeBlock(): string | null {
		const buf = this.#buffer;
		const lfIndex = buf.indexOf('\n\n');
		const crlfIndex = buf.indexOf('\r\n\r\n');
		let end = -1;
		let sepLength = 0;
		if (lfIndex !== -1 && (crlfIndex === -1 || lfIndex < crlfIndex)) {
			end = lfIndex;
			sepLength = 2;
		} else if (crlfIndex !== -1) {
			end = crlfIndex;
			sepLength = 4;
		}
		if (end === -1) return null;
		const block = buf.slice(0, end);
		this.#buffer = buf.slice(end + sepLength);
		return block;
	}
}

function parseLogBlock(block: string): LogStreamEvent | null {
	let eventName = '';
	const dataLines: string[] = [];
	for (const line of block.split(/\r?\n/)) {
		if (line.startsWith(':')) continue;
		const colon = line.indexOf(':');
		const field = colon === -1 ? line : line.slice(0, colon);
		const value = colon === -1 ? '' : line.slice(colon + 1).replace(/^ /, '');
		if (field === 'event') eventName = value;
		else if (field === 'data') dataLines.push(value);
	}
	if (eventName === '' || dataLines.length === 0) return null;
	let payload: Record<string, unknown>;
	try {
		payload = JSON.parse(dataLines.join('\n')) as Record<string, unknown>;
	} catch {
		return null;
	}
	if (eventName === 'hello') {
		const captureLevel = payload.capture_level;
		return {
			kind: 'hello',
			bootId: typeof payload.boot_id === 'string' ? payload.boot_id : '',
			oldestSeq: typeof payload.oldest_seq === 'number' ? payload.oldest_seq : 0,
			latestSeq: typeof payload.latest_seq === 'number' ? payload.latest_seq : 0,
			captureLevel:
				typeof captureLevel === 'string' && CAPTURE_LEVELS.has(captureLevel)
					? (captureLevel as CaptureLevel)
					: 'info',
			dropped: typeof payload.dropped === 'number' ? payload.dropped : 0
		};
	}
	if (eventName === 'gap') {
		return {
			kind: 'gap',
			from: typeof payload.from === 'number' ? payload.from : 0,
			to: typeof payload.to === 'number' ? payload.to : 0,
			reason: typeof payload.reason === 'string' ? payload.reason : 'evicted'
		};
	}
	if (eventName !== 'log') return null;
	const level = payload.level;
	if (typeof level !== 'string' || !RECORD_LEVELS.has(level)) return null;
	if (typeof payload.seq !== 'number' || typeof payload.ts_ms !== 'number') return null;
	const fields: Record<string, string | number | boolean> = {};
	if (
		payload.fields !== null &&
		typeof payload.fields === 'object' &&
		!Array.isArray(payload.fields)
	) {
		for (const [key, value] of Object.entries(payload.fields as Record<string, unknown>)) {
			if (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') {
				fields[key] = value;
			}
		}
	}
	const message = stripTerminalControls(typeof payload.message === 'string' ? payload.message : '');
	const segments = sanitizeLogSegments(payload.segments);
	return {
		kind: 'log',
		record: {
			seq: payload.seq,
			tsMs: payload.ts_ms,
			level: level as LogRecord['level'],
			target: stripTerminalControls(typeof payload.target === 'string' ? payload.target : ''),
			message,
			fields,
			traceId: typeof payload.trace_id === 'string' ? payload.trace_id : null,
			segments:
				segments.length > 0
					? segments
					: message === ''
						? []
						: [{ text: message, fg: null, bold: false, dim: false, italic: false }],
			line: typeof payload.line === 'string' ? payload.line : ''
		}
	};
}

/** Maps a pre-stream JSON error body onto a LogsApiError. */
async function observabilityError(response: Response): Promise<LogsApiError> {
	const retryAfter = Number(response.headers.get('retry-after'));
	const retryAfterMs =
		response.headers.get('retry-after') !== null && Number.isFinite(retryAfter)
			? retryAfter * 1_000
			: undefined;
	try {
		const body: unknown = await response.json();
		if (body !== null && typeof body === 'object' && 'error' in body) {
			const error = (body as { error: unknown }).error;
			if (error !== null && typeof error === 'object') {
				const code = (error as { code?: unknown }).code;
				const message = (error as { message?: unknown }).message;
				if (typeof code === 'string' && typeof message === 'string') {
					// A JSON 404 envelope still means "no backend here":
					// keep the server's words but tag the status so the
					// controller treats it as terminal, not retryable.
					return new LogsApiError(
						code,
						response.status === 404 ? BACKEND_NOT_FOUND_MESSAGE : message,
						retryAfterMs,
						response.status
					);
				}
			}
		}
	} catch {
		// Non-JSON error body: fall through to the status-based message.
	}
	return new LogsApiError(
		'http_error',
		response.status === 404
			? BACKEND_NOT_FOUND_MESSAGE
			: `The local server responded with status ${response.status}.`,
		retryAfterMs,
		response.status
	);
}

/**
 * True when a response is the SPA shell (HTML) rather than the JSON/SSE
 * the observability routes speak — the signature of a server-mode
 * artifact copied onto a static host. Treated like a missing backend.
 */
function isHtmlShell(response: Response): boolean {
	const contentType = response.headers.get('content-type') ?? '';
	return contentType.toLowerCase().includes('text/html');
}

function htmlShellError(): LogsApiError {
	return new LogsApiError('http_error', BACKEND_NOT_FOUND_MESSAGE, undefined, 404);
}

function isAbortError(error: unknown): boolean {
	return (
		typeof error === 'object' &&
		error !== null &&
		(error as { name?: unknown }).name === 'AbortError'
	);
}

/** Mints the server-issued observability session (strict empty body). */
export async function mintLogSession(fetchFn: typeof fetch = fetch): Promise<void> {
	let response: Response;
	try {
		response = await fetchFn('/api/observability/session', {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			credentials: 'same-origin',
			body: '{}'
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new LogsApiError(
			'unreachable',
			'The local log server is not reachable. Is `vaelstan-server` running?'
		);
	}
	if (!response.ok) throw await observabilityError(response);
	if (isHtmlShell(response)) throw htmlShellError();
}

/** Fetches the observability status (capture level, ring, boot id). */
export async function fetchLogStatus(
	fetchFn: typeof fetch = fetch
): Promise<{ bootId: string; captureLevel: CaptureLevel }> {
	let response: Response;
	try {
		response = await fetchFn('/api/observability/status', {
			credentials: 'same-origin',
			headers: { Accept: 'application/json' }
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new LogsApiError(
			'unreachable',
			'The local log server is not reachable. Is `vaelstan-server` running?'
		);
	}
	if (!response.ok) throw await observabilityError(response);
	if (isHtmlShell(response)) throw htmlShellError();
	const body = (await response.json()) as Record<string, unknown>;
	const captureLevel = body.capture_level;
	return {
		bootId: typeof body.boot_id === 'string' ? body.boot_id : '',
		captureLevel:
			typeof captureLevel === 'string' && CAPTURE_LEVELS.has(captureLevel)
				? (captureLevel as CaptureLevel)
				: 'info'
	};
}

/** Sets the server capture level (guarded server-side by session). */
export async function setLogCaptureLevel(
	level: CaptureLevel,
	fetchFn: typeof fetch = fetch
): Promise<CaptureLevel> {
	let response: Response;
	try {
		response = await fetchFn('/api/observability/level', {
			method: 'POST',
			headers: { 'Content-Type': 'application/json' },
			credentials: 'same-origin',
			body: JSON.stringify({ level })
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new LogsApiError(
			'unreachable',
			'The local log server is not reachable. Is `vaelstan-server` running?'
		);
	}
	if (!response.ok) throw await observabilityError(response);
	if (isHtmlShell(response)) throw htmlShellError();
	const body = (await response.json()) as Record<string, unknown>;
	const applied = body.capture_level;
	return typeof applied === 'string' && CAPTURE_LEVELS.has(applied)
		? (applied as CaptureLevel)
		: level;
}

export interface StreamLogOptions {
	/** Last sequence seen (0 = replay everything retained). */
	after: number;
	signal: AbortSignal;
	fetchFn?: typeof fetch;
	onEvent: (event: LogStreamEvent) => void;
}

/**
 * Reads one SSE connection to its end (or abort). Resolves when the
 * server closes the stream; throws {@link LogsApiError} for pre-stream
 * refusals and the abort signal's `AbortError` when cancelled.
 */
export async function streamLogEvents(options: StreamLogOptions): Promise<void> {
	const fetchFn = options.fetchFn ?? fetch;
	let response: Response;
	try {
		response = await fetchFn(`/api/observability/logs/stream?after=${options.after}`, {
			credentials: 'same-origin',
			headers: { Accept: 'text/event-stream' },
			signal: options.signal
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new LogsApiError(
			'unreachable',
			'The local log server is not reachable. Is `vaelstan-server` running?'
		);
	}
	if (!response.ok) throw await observabilityError(response);
	if (isHtmlShell(response)) throw htmlShellError();
	if (response.body === null) {
		throw new LogsApiError('malformed_stream', 'The log stream ended unexpectedly.');
	}
	const reader = response.body.getReader();
	const cancelOnAbort = () => {
		void reader.cancel().catch(() => undefined);
	};
	options.signal.addEventListener('abort', cancelOnAbort, { once: true });
	const decoder = new TextDecoder();
	const parser = new LogSseParser();
	try {
		for (;;) {
			const { done, value } = await reader.read();
			if (done) break;
			for (const event of parser.feed(decoder.decode(value, { stream: true }))) {
				options.onEvent(event);
			}
		}
		for (const event of parser.feed(decoder.decode())) options.onEvent(event);
	} catch (error) {
		if (isAbortError(error) || options.signal.aborted) {
			throw new DOMException('aborted', 'AbortError');
		}
		throw error;
	} finally {
		options.signal.removeEventListener('abort', cancelOnAbort);
	}
	if (options.signal.aborted) throw new DOMException('aborted', 'AbortError');
}
