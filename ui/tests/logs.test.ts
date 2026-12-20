import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, describe, expect, it, vi } from 'vitest';
import LogDock from '../src/lib/components/logs/LogDock.svelte';
import {
	LogSseParser,
	LogsApiError,
	formatLogTime,
	isBannedHueHex,
	plainLogLine,
	sanitizeLogSegments,
	streamLogEvents,
	type LogRecord
} from '#lib/logs/client.js';
import { LogsController } from '#lib/logs/controller.svelte.js';

function record(overrides: Partial<LogRecord> = {}): LogRecord {
	return {
		seq: 1,
		tsMs: 1_766_000_000_000,
		level: 'info',
		target: 'vaelstan_server::provider',
		message: 'Chat turn finished',
		fields: { outcome: 'ok' },
		traceId: 'a'.repeat(32),
		segments: [{ text: 'Chat turn finished', fg: null, bold: false, dim: false, italic: false }],
		line: '1766000000000 INFO vaelstan_server::provider Chat turn finished outcome=ok',
		...overrides
	};
}

function logBlock(payload: unknown): string {
	return `event: log\ndata: ${JSON.stringify(payload)}\n\n`;
}

function recordPayload(overrides: Record<string, unknown> = {}): Record<string, unknown> {
	const r = record();
	return {
		seq: r.seq,
		ts_ms: r.tsMs,
		level: r.level,
		target: r.target,
		message: r.message,
		fields: r.fields,
		trace_id: r.traceId,
		segments: r.segments,
		line: r.line,
		...overrides
	};
}

describe('log stream parsing and sanitizing', () => {
	it('parses hello, log, and gap events across chunk splits', () => {
		const parser = new LogSseParser();
		const text =
			': keep-alive\r\nevent: hello\r\ndata: {"kind":"hello","boot_id":"b","oldest_seq":1,"latest_seq":3,"capture_level":"debug","dropped":0}\r\n\r\n' +
			logBlock(recordPayload()) +
			'event: gap\ndata: {"kind":"gap","from":2,"to":4,"reason":"evicted"}\n\n';
		expect(parser.feed(text.slice(0, 40))).toEqual([]);
		const events = parser.feed(text.slice(40));
		expect(events[0]).toEqual(
			expect.objectContaining({ kind: 'hello', captureLevel: 'debug', latestSeq: 3 })
		);
		expect(events[1]).toEqual(
			expect.objectContaining({ kind: 'log', record: expect.objectContaining({ seq: 1 }) })
		);
		expect(events[2]).toEqual({ kind: 'gap', from: 2, to: 4, reason: 'evicted' });
	});

	it('keeps safe truecolor segments and neutralizes banned or malformed ones', () => {
		const segments = sanitizeLogSegments([
			{ text: 'ready', fg: '#D97706', bold: true, dim: false, italic: false },
			{ text: 'cyan', fg: '#00b0cc', bold: false, dim: false, italic: false },
			{ text: 'junk', fg: 'red; background:url(x)', bold: 'yes', dim: false, italic: false },
			{ text: 'esc\u001b[31minside', fg: null, bold: false, dim: true, italic: false }
		]);
		expect(segments[0]).toEqual({
			text: 'ready',
			fg: '#d97706',
			bold: true,
			dim: false,
			italic: false
		});
		expect(segments[1].fg).toBeNull();
		expect(segments[2].fg).toBeNull();
		expect(segments[2].bold).toBe(false);
		expect(segments[3].text).toBe('escinside');
		expect(segments[3].dim).toBe(true);
	});

	it('bans the cyan/teal hue band and allows the rest', () => {
		expect(isBannedHueHex('#00b0cc')).toBe(true);
		expect(isBannedHueHex('#00ffff')).toBe(true);
		expect(isBannedHueHex('#d97706')).toBe(false);
		expect(isBannedHueHex('#2456c8')).toBe(false);
		expect(isBannedHueHex('#808080')).toBe(false);
		expect(isBannedHueHex('not-a-color')).toBe(false);
	});

	it('formats times and plain lines without escapes', () => {
		expect(formatLogTime(1_766_000_000_000)).toMatch(/^\d{2}:\d{2}:\d{2}\.\d{3}$/);
		expect(formatLogTime(-1)).toBe('');
		expect(plainLogLine(record())).toContain('INFO vaelstan_server::provider');
		expect(plainLogLine(record({ line: 'plain\u001b[31mred' }))).not.toContain('\u001b');
	});

	it('streams events and maps a disabled refusal onto LogsApiError', async () => {
		const body = logBlock(recordPayload());
		const stream = new ReadableStream<Uint8Array>({
			start(controller) {
				controller.enqueue(new TextEncoder().encode(body));
				controller.close();
			}
		});
		const seen: string[] = [];
		await streamLogEvents({
			after: 0,
			signal: new AbortController().signal,
			fetchFn: (async () =>
				({
					ok: true,
					status: 200,
					headers: new Headers(),
					body: stream
				}) as unknown as Response) as typeof fetch,
			onEvent: (event) => seen.push(event.kind)
		});
		expect(seen).toEqual(['log']);

		const refused = streamLogEvents({
			after: 0,
			signal: new AbortController().signal,
			fetchFn: (async () =>
				({
					ok: false,
					status: 503,
					headers: new Headers(),
					body: null,
					json: async () => ({
						error: { code: 'obs_disabled', message: 'Log streaming is not enabled on this server.' }
					})
				}) as unknown as Response) as typeof fetch,
			onEvent: () => undefined
		});
		await expect(refused).rejects.toMatchObject({ code: 'obs_disabled' });
		await expect(refused).rejects.toBeInstanceOf(LogsApiError);
	});
});

interface HeldStream {
	stream: ReadableStream<Uint8Array>;
	enqueue(text: string): void;
}

function heldStream(): HeldStream {
	let controller: ReadableStreamDefaultController<Uint8Array> | null = null;
	const stream = new ReadableStream<Uint8Array>({
		start(c) {
			controller = c;
		}
	});
	return {
		stream,
		enqueue(text) {
			controller?.enqueue(new TextEncoder().encode(text));
		}
	};
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

function okJson(body: unknown): Response {
	return {
		ok: true,
		status: 200,
		headers: new Headers(),
		body: null,
		json: async () => body
	} as unknown as Response;
}

function errorJson(status: number, code: string, message: string): Response {
	return {
		ok: false,
		status,
		headers: new Headers(),
		body: null,
		json: async () => ({ error: { code, message } })
	} as unknown as Response;
}

describe('LogsController', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	it('streams, deduplicates, pauses, resumes with replay, and clears only the view', async () => {
		const held: HeldStream[] = [];
		const streamUrls: string[] = [];
		const fetchFn = vi.fn(async (url: unknown, init?: RequestInit) => {
			const target = String(url);
			if (target.includes('/session')) return okJson({ ok: true });
			if (target.includes('/status'))
				return okJson({ boot_id: 'b'.repeat(32), capture_level: 'info' });
			if (target.includes('/level')) {
				const sent = JSON.parse(String(init?.body ?? '{}')) as { level: string };
				return okJson({ capture_level: sent.level });
			}
			if (target.includes('/logs/stream')) {
				streamUrls.push(target);
				const next = heldStream();
				held.push(next);
				return {
					ok: true,
					status: 200,
					headers: new Headers(),
					body: next.stream
				} as unknown as Response;
			}
			throw new Error(`unexpected fetch ${target}`);
		});
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});

		const opening = logs.open();
		await vi.waitFor(() => expect(held.length).toBe(1));
		held[0].enqueue(
			'event: hello\ndata: {"kind":"hello","boot_id":"' +
				'b'.repeat(32) +
				'","oldest_seq":1,"latest_seq":0,"capture_level":"info","dropped":0}\n\n'
		);
		held[0].enqueue(logBlock(recordPayload()));
		held[0].enqueue(logBlock(recordPayload())); // duplicate seq: dropped
		held[0].enqueue(
			logBlock(recordPayload({ seq: 2, level: 'error', message: 'Chat turn failed' }))
		);
		await vi.waitFor(() => expect(logs.entries.length).toBe(2));
		expect(logs.status).toBe('live');
		expect(logs.lastSeq).toBe(2);

		logs.pause();
		await opening;
		expect(logs.status).toBe('paused');

		logs.resume();
		await vi.waitFor(() => expect(held.length).toBe(2));
		expect(streamUrls[1]).toContain('after=2');
		held[1].enqueue(logBlock(recordPayload({ seq: 3, message: 'Chat turn started' })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(3));

		logs.clearView();
		expect(logs.entries).toEqual([]);
		expect(logs.lastSeq, 'clearing the view keeps the resume point').toBe(3);

		const applied = await logs.applyCaptureLevel('debug');
		expect(applied).toBe(true);
		expect(logs.captureLevel).toBe('debug');

		logs.pause();
	});

	it('shares one stream across consumers and stops only at the last release', async () => {
		const held: HeldStream[] = [];
		const streamUrls: string[] = [];
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/session')) return okJson({ ok: true });
			if (target.includes('/status'))
				return okJson({ boot_id: 'b'.repeat(32), capture_level: 'info' });
			if (target.includes('/logs/stream')) {
				streamUrls.push(target);
				const next = heldStream();
				held.push(next);
				return {
					ok: true,
					status: 200,
					headers: new Headers(),
					body: next.stream
				} as unknown as Response;
			}
			throw new Error(`unexpected fetch ${target}`);
		});
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		const hello =
			'event: hello\ndata: {"kind":"hello","boot_id":"' +
			'b'.repeat(32) +
			'","oldest_seq":1,"latest_seq":0,"capture_level":"info","dropped":0}\n\n';

		// Two consumers (route page + dock) share exactly one stream.
		logs.acquire();
		logs.acquire();
		expect(logs.consumerCount).toBe(2);
		await vi.waitFor(() => expect(held.length).toBe(1));
		held[0].enqueue(hello);
		held[0].enqueue(logBlock(recordPayload({ seq: 1 })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(1));

		// First release (dock closes over the page): stream keeps running.
		logs.release();
		expect(logs.consumerCount).toBe(1);
		held[0].enqueue(logBlock(recordPayload({ seq: 2, message: 'still flowing' })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(2));
		expect(streamUrls).toHaveLength(1);

		// Last release (/logs unmounts): connection stops, state survives.
		logs.release();
		await vi.waitFor(() => expect(logs.status).toBe('idle'));
		expect(logs.lastSeq).toBe(2);

		// Re-acquire resumes from the cursor with no duplicates on replay.
		logs.acquire();
		await vi.waitFor(() => expect(held.length).toBe(2));
		expect(streamUrls[1]).toContain('after=2');
		held[1].enqueue(logBlock(recordPayload({ seq: 2, message: 'replayed duplicate' })));
		held[1].enqueue(logBlock(recordPayload({ seq: 3, message: 'fresh' })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(3));
		expect(logs.entries.map((e) => (e.type === 'log' ? e.record.seq : -1))).toEqual([1, 2, 3]);
		logs.release();
	});

	it('keeps a user pause across consumer churn until explicit resume', async () => {
		const held: HeldStream[] = [];
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/session')) return okJson({ ok: true });
			if (target.includes('/status'))
				return okJson({ boot_id: 'b'.repeat(32), capture_level: 'info' });
			if (target.includes('/logs/stream')) {
				const next = heldStream();
				held.push(next);
				return {
					ok: true,
					status: 200,
					headers: new Headers(),
					body: next.stream
				} as unknown as Response;
			}
			throw new Error(`unexpected fetch ${target}`);
		});
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});

		logs.acquire();
		await vi.waitFor(() => expect(held.length).toBe(1));
		held[0].enqueue(logBlock(recordPayload({ seq: 1 })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(1));

		logs.pause();
		expect(logs.status).toBe('paused');
		expect(logs.userPaused).toBe(true);

		// A second consumer arriving (and later leaving) must not resume.
		logs.acquire();
		await sleep(50);
		expect(held.length).toBe(1);
		expect(logs.status).toBe('paused');
		logs.release();
		logs.release();
		expect(logs.status).toBe('paused');
		logs.acquire();
		await sleep(50);
		expect(held.length).toBe(1);
		expect(logs.status).toBe('paused');

		// Explicit resume restarts from the cursor.
		logs.resume();
		await vi.waitFor(() => expect(held.length).toBe(2));
		held[1].enqueue(logBlock(recordPayload({ seq: 2, message: 'resumed' })));
		await vi.waitFor(() => expect(logs.entries.length).toBe(2));
		logs.release();
	});

	it('reports the standardized disabled state and stops', async () => {
		const fetchFn = vi.fn(async () =>
			errorJson(503, 'obs_disabled', 'Log streaming is not enabled on this server.')
		);
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		await logs.open();
		expect(logs.status).toBe('disabled');
		expect(logs.errorMessage).toContain('not enabled');
		expect(fetchFn).toHaveBeenCalledTimes(1);
	});

	it('treats a non-JSON 404 (static host, no backend) as terminal, with no retry loop', async () => {
		const fetchFn = vi.fn(
			async () =>
				({
					ok: false,
					status: 404,
					headers: new Headers(),
					body: null,
					json: async () => {
						throw new SyntaxError('Unexpected token < in JSON');
					}
				}) as unknown as Response
		);
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		await logs.open();
		expect(logs.status).toBe('error');
		expect(logs.errorMessage).toContain('not found at this origin (status 404)');
		expect(fetchFn, 'session mint is attempted once, never retried').toHaveBeenCalledTimes(1);
	});

	it('treats a JSON 404 envelope as terminal too', async () => {
		const fetchFn = vi.fn(async () => errorJson(404, 'not_found', 'Not found.'));
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		await logs.open();
		expect(logs.status).toBe('error');
		expect(logs.errorMessage).toContain('not found at this origin (status 404)');
		expect(fetchFn).toHaveBeenCalledTimes(1);
	});
});

describe('LogDock', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	function seededController(): LogsController {
		const logs = new LogsController({
			fetchFn: (async () => {
				throw new Error('no network in component test');
			}) as unknown as typeof fetch
		});
		logs.captureLevel = 'info';
		logs.status = 'live';
		logs.entries = [
			{ type: 'log', id: 'log-1', record: record() },
			{
				type: 'gap',
				id: 'gap-2-4',
				from: 2,
				to: 4,
				reason: 'evicted'
			},
			{
				type: 'log',
				id: 'log-5',
				record: record({
					seq: 5,
					level: 'error',
					message: 'Chat turn failed',
					fields: { outcome: 'provider_error' },
					segments: [
						{ text: 'Chat turn failed', fg: '#d97706', bold: true, dim: false, italic: false }
					],
					line: '1766000000005 ERROR vaelstan_server::provider Chat turn failed outcome=provider_error'
				})
			}
		];
		return logs;
	}

	it('renders time, severity, source, message, fields, and the gap marker as text', () => {
		const logs = seededController();
		render(LogDock, { props: { controller: logs, onClose: () => undefined } });
		expect(screen.getByText(/Chat turn finished/)).toBeTruthy();
		expect(screen.getByText(/outcome=ok/)).toBeTruthy();
		expect(screen.getByText(/missing seq 2–4 \(evicted\)/)).toBeTruthy();
		const styled = screen.getByText('Chat turn failed');
		// jsdom normalizes the hex truecolor to its rgb() form.
		expect(styled.getAttribute('style')).toContain('rgb(217, 119, 6)');
		expect(styled.getAttribute('style')).toContain('font-weight: 700');
		for (const script of document.querySelectorAll('script')) {
			expect(script.textContent).not.toContain('provider_error');
		}
	});

	it('filters the view without touching entries, and gaps stay visible', async () => {
		const logs = seededController();
		render(LogDock, { props: { controller: logs, onClose: () => undefined } });
		await fireEvent.input(screen.getByLabelText('Filter shown logs'), {
			target: { value: 'provider_error' }
		});
		expect(screen.queryByText(/Chat turn finished/)).toBeNull();
		expect(screen.getByText(/Chat turn failed/)).toBeTruthy();
		expect(screen.getByText(/missing seq 2–4/)).toBeTruthy();
		expect(logs.entries.length, 'filtering is view-only').toBe(3);
	});

	it('copies plain text, toggles follow and pause, and clears only the view', async () => {
		const logs = seededController();
		const writeText = vi.fn(async (_text: string) => undefined);
		Object.defineProperty(navigator, 'clipboard', {
			value: { writeText },
			configurable: true
		});
		render(LogDock, { props: { controller: logs, onClose: () => undefined } });

		const follow = screen.getByRole('button', { name: /Follow/ });
		expect(follow.getAttribute('aria-pressed')).toBe('true');
		await fireEvent.click(follow);
		expect(follow.getAttribute('aria-pressed')).toBe('false');

		await fireEvent.click(screen.getByRole('button', { name: /Copy/ }));
		expect(writeText).toHaveBeenCalledTimes(1);
		const copied = String(writeText.mock.calls[0][0]);
		expect(copied).toContain('INFO vaelstan_server::provider Chat turn finished');
		expect(copied).toContain('missing seq 2–4');
		expect(copied).not.toContain('\u001b');

		await fireEvent.click(screen.getByRole('button', { name: /Pause/ }));
		expect(logs.status).toBe('paused');
		expect(screen.getByRole('button', { name: /Resume/ })).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: /Clear view/ }));
		expect(logs.entries).toEqual([]);
	});

	it('compact mode collapses capture controls into a menu', async () => {
		const logs = seededController();
		render(LogDock, { props: { controller: logs, onClose: () => undefined, compact: true } });
		// No standalone Apply button or capture select in compact chrome;
		// the capture controls live behind the menu trigger instead.
		expect(screen.queryByRole('button', { name: /^Apply capture$/ })).toBeNull();
		expect(document.querySelector('#log-capture-level')).toBeNull();
		expect(document.querySelector('[data-slot="dropdown-menu-content"]')).toBeNull();
		const trigger = screen.getByRole('button', { name: /Open capture level menu/ });
		await fireEvent.click(trigger);
		expect(await screen.findByRole('menuitemradio', { name: 'Debug' })).toBeTruthy();
		expect(screen.getByRole('menuitem', { name: 'Apply capture' })).toBeTruthy();
	});

	it('closes on Escape inside the dock and via the close button', async () => {
		const logs = seededController();
		const onClose = vi.fn();
		render(LogDock, { props: { controller: logs, onClose } });
		await fireEvent.keyDown(screen.getByLabelText('Filter shown logs'), { key: 'Escape' });
		expect(onClose).toHaveBeenCalledTimes(1);
		await fireEvent.click(screen.getByRole('button', { name: 'Close logs' }));
		expect(onClose).toHaveBeenCalledTimes(2);
	});

	it('has no axe violations', async () => {
		const logs = seededController();
		const { container } = render(LogDock, {
			props: { controller: logs, onClose: () => undefined }
		});
		const results = await axe(container);
		expect(results.violations).toEqual([]);
	});
});
