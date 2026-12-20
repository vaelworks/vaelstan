/**
 * Client for the loopback chat sample backend (`POST /api/chat/turns`).
 *
 * One request per turn, streamed back as normalized Server-Sent Events.
 * This module owns the wire details: JSON request shape, reading the
 * conversation id from the response header, incremental SSE parsing
 * across arbitrary chunk boundaries (including split UTF-8), and mapping
 * pre-stream JSON errors and in-stream error events onto {@link ChatApiError}.
 *
 * It never retries. A `turn_id` is generated fresh for every attempt; if a
 * turn fails or is cancelled the caller surfaces that and the next send
 * uses a new id. Nothing but the typed text is sent — no workspace files,
 * no provider or session details (the opaque conversation id issued by the
 * server is the only state carried between turns).
 */

/** A failure from the chat endpoint, with the server's stable code. */
export class ChatApiError extends Error {
	/** Stable machine-readable code from the server, or a local one. */
	readonly code: string;
	/** True when streaming had begun (an `error` event or broken stream). */
	readonly inStream: boolean;

	constructor(code: string, message: string, inStream = false) {
		super(message);
		this.name = 'ChatApiError';
		this.code = code;
		this.inStream = inStream;
	}
}

/** One normalized SSE payload from the server. */
export interface ChatStreamEvent {
	conversation: string;
	turnId: string;
	seq: number;
	kind: 'delta' | 'done' | 'error';
	text?: string;
	code?: string;
	message?: string;
}

/** True for an abort rejection (a DOMException, which is not an Error). */
export function isAbortError(error: unknown): boolean {
	return (
		typeof error === 'object' &&
		error !== null &&
		(error as { name?: unknown }).name === 'AbortError'
	);
}

/** A fresh, unguessable idempotency key for one turn attempt. */
export function newTurnId(): string {
	const available = globalThis.crypto;
	if (available && typeof available.randomUUID === 'function') {
		return available.randomUUID();
	}
	const bytes = new Uint8Array(16);
	available.getRandomValues(bytes);
	bytes[6] = (bytes[6] & 0x0f) | 0x40;
	bytes[8] = (bytes[8] & 0x3f) | 0x80;
	const hex = [...bytes].map((b) => b.toString(16).padStart(2, '0')).join('');
	return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

interface RawBlock {
	event: string;
	data: string;
}

/**
 * Incremental SSE parser. Feed decoded text in any chunking; complete
 * events (blocks separated by a blank line) come back parsed. Handles
 * `\n` and `\r\n` line endings, multiple `data:` lines per block, and
 * ignores comment lines and unknown fields.
 */
export class SseParser {
	#buffer = '';

	feed(text: string): ChatStreamEvent[] {
		this.#buffer += text;
		const events: ChatStreamEvent[] = [];
		for (;;) {
			const block = this.#takeBlock();
			if (block === null) break;
			const parsed = parseBlock(block);
			if (parsed !== null) events.push(parsed);
		}
		return events;
	}

	/** Any unterminated trailing text (normally empty when the server is done). */
	get remainder(): string {
		return this.#buffer;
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

function parseBlock(block: string): ChatStreamEvent | null {
	const raw: RawBlock = { event: '', data: '' };
	const dataLines: string[] = [];
	for (const line of block.split(/\r?\n/)) {
		if (line.startsWith(':')) continue;
		const colon = line.indexOf(':');
		const field = colon === -1 ? line : line.slice(0, colon);
		const value = colon === -1 ? '' : line.slice(colon + 1).replace(/^ /, '');
		if (field === 'event') raw.event = value;
		else if (field === 'data') dataLines.push(value);
	}
	raw.data = dataLines.join('\n');
	if (raw.event !== 'delta' && raw.event !== 'done' && raw.event !== 'error') return null;
	if (raw.data === '') return null;

	let payload: Record<string, unknown>;
	try {
		payload = JSON.parse(raw.data) as Record<string, unknown>;
	} catch {
		throw new ChatApiError(
			'malformed_stream',
			'The reply could not be read. Please try again.',
			true
		);
	}
	const kind =
		payload.kind === 'delta' || payload.kind === 'done' || payload.kind === 'error'
			? payload.kind
			: raw.event;
	return {
		conversation: typeof payload.conversation === 'string' ? payload.conversation : '',
		turnId: typeof payload.turn_id === 'string' ? payload.turn_id : '',
		seq: typeof payload.seq === 'number' ? payload.seq : 0,
		kind,
		text: typeof payload.text === 'string' ? payload.text : undefined,
		code: typeof payload.code === 'string' ? payload.code : undefined,
		message: typeof payload.message === 'string' ? payload.message : undefined
	};
}

export interface StreamChatTurnOptions {
	/** Prompt text typed by the user. Sent exactly as given. */
	text: string;
	/** Server-issued conversation id, or null for the first turn. */
	conversationId: string | null;
	turnId: string;
	signal: AbortSignal;
	fetchFn?: typeof fetch;
	onDelta: (text: string) => void;
	onConversation: (conversationId: string) => void;
}

/**
 * Send one turn and stream the reply. Resolves with the conversation id
 * on the terminal `done` event. Throws {@link ChatApiError} for
 * pre-stream rejections and in-stream error events, and the abort signal's
 * own `AbortError` when cancelled. Never retries.
 */
export async function streamChatTurn(options: StreamChatTurnOptions): Promise<string> {
	const fetchFn = options.fetchFn ?? fetch;
	const body: Record<string, string> = { turn_id: options.turnId, text: options.text };
	if (options.conversationId !== null) body.conversation = options.conversationId;

	let response: Response;
	try {
		response = await fetchFn('/api/chat/turns', {
			method: 'POST',
			headers: {
				'Content-Type': 'application/json',
				Accept: 'text/event-stream',
				// Approved trace baggage: the typed ui.area enum member the
				// server records for this turn's local trace. No other
				// context (ids, files, prompts) ever travels in a header.
				baggage: 'ui.area=chat'
			},
			credentials: 'same-origin',
			body: JSON.stringify(body),
			signal: options.signal
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new ChatApiError(
			'unreachable',
			'The local chat server is not reachable. Is `vaelstan-server` running?'
		);
	}

	if (!response.ok) {
		throw await preStreamError(response);
	}

	let conversationId = response.headers.get('x-chat-conversation') ?? '';
	if (conversationId !== '') options.onConversation(conversationId);

	if (response.body === null) {
		throw new ChatApiError(
			'malformed_stream',
			'The conversation ended before the reply finished.',
			true
		);
	}

	const reader = response.body.getReader();
	const decoder = new TextDecoder();
	const parser = new SseParser();
	let sawTerminal = false;

	try {
		for (;;) {
			const { done, value } = await reader.read();
			if (done) break;
			// stream:true keeps multi-byte characters split across chunks intact.
			const events = parser.feed(decoder.decode(value, { stream: true }));
			for (const event of events) {
				if (event.conversation !== '') {
					conversationId = event.conversation;
					options.onConversation(conversationId);
				}
				if (event.kind === 'delta') {
					if (event.text) options.onDelta(event.text);
				} else if (event.kind === 'done') {
					sawTerminal = true;
				} else {
					throw new ChatApiError(
						event.code ?? 'provider_error',
						event.message ?? 'The reply failed.',
						true
					);
				}
			}
			if (sawTerminal) break;
		}
	} catch (error) {
		if (error instanceof ChatApiError) throw error;
		if (isAbortError(error)) throw error;
		throw new ChatApiError(
			'malformed_stream',
			'The conversation ended before the reply finished.',
			true
		);
	} finally {
		if (sawTerminal) {
			// Release the connection promptly; the turn is complete.
			await reader.cancel().catch(() => undefined);
		}
	}

	if (!sawTerminal) {
		// Flush any final decoded text before declaring the stream broken.
		const tail = parser.feed(decoder.decode());
		if (tail.some((event) => event.kind === 'done')) {
			sawTerminal = true;
		} else if (tail.length > 0) {
			for (const event of tail) {
				if (event.kind === 'delta' && event.text) options.onDelta(event.text);
				if (event.kind === 'error') {
					throw new ChatApiError(
						event.code ?? 'provider_error',
						event.message ?? 'The reply failed.',
						true
					);
				}
			}
		}
	}
	if (!sawTerminal) {
		throw new ChatApiError(
			'malformed_stream',
			'The conversation ended before the reply finished.',
			true
		);
	}
	return conversationId;
}

/** Map a pre-stream JSON error body onto a ChatApiError, never leaking more. */
async function preStreamError(response: Response): Promise<ChatApiError> {
	try {
		const body: unknown = await response.json();
		if (body !== null && typeof body === 'object' && 'error' in body) {
			const error = (body as { error: unknown }).error;
			if (error !== null && typeof error === 'object') {
				const code = (error as { code?: unknown }).code;
				const message = (error as { message?: unknown }).message;
				if (typeof code === 'string' && typeof message === 'string') {
					return new ChatApiError(code, message);
				}
			}
		}
	} catch {
		// Non-JSON error body (e.g. a dev-server fallback page): fall through.
	}
	return new ChatApiError(
		'http_error',
		response.status === 404
			? 'The local server was not found at this origin (status 404). Start `vaelstan-server` and serve this build through it, or use the static preview build.'
			: `The local chat server responded with status ${response.status}.`
	);
}

/** Split assistant text into prose and fenced-code segments for rendering. */
export function splitFencedCode(text: string): { type: 'text' | 'code'; text: string }[] {
	const segments: { type: 'text' | 'code'; text: string }[] = [];
	const fence = /```[^\n]*\n?([\s\S]*?)(?:```|$)/g;
	let last = 0;
	let match: RegExpExecArray | null;
	while ((match = fence.exec(text)) !== null) {
		if (match.index > last) {
			segments.push({ type: 'text', text: text.slice(last, match.index) });
		}
		segments.push({ type: 'code', text: match[1].replace(/\n$/, '') });
		last = match.index + match[0].length;
		if (!match[0].endsWith('```')) break;
	}
	if (last < text.length) segments.push({ type: 'text', text: text.slice(last) });
	return segments;
}
