import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, describe, expect, it, vi } from 'vitest';
import DiagnosticsDock from '#lib/components/diagnostics/DiagnosticsDock.svelte';
import TraceDockHarness from './trace-dock-harness.svelte';
import StreamOwnershipHarness from './stream-ownership-harness.svelte';
import { parseSgrSegments, MAX_ANSI_SEGMENTS } from '#lib/logs/ansi.js';
import { isBannedHueHex, plainLogLine } from '#lib/logs/client.js';
import {
	pipelineExampleErrors,
	pipelineExampleRecords,
	PIPELINE_EXAMPLE_TRACE_A,
	PIPELINE_EXAMPLE_TRACE_B
} from '#lib/logs/pipeline-example.js';
import {
	localActivityCounts,
	localErrorRows,
	localTraceDetail,
	localTraceId,
	localTraceSummaries
} from '#lib/diagnostics/local-diagnostics.js';
import { spanBars } from '#lib/diagnostics/client.js';
import { ActivityController } from '#lib/activity/controller.svelte.js';
import { DiagnosticsController } from '#lib/diagnostics/controller.svelte.js';
import { LogsController } from '#lib/logs/controller.svelte.js';
import { MetricsController } from '#lib/metrics/controller.svelte.js';
import { parseTracesPayload } from '#lib/diagnostics/client.js';
import type { ActivityEntry } from '#lib/activity/client.js';

const TRACE = 'a'.repeat(32);
const ROOT = 'b'.repeat(16);
const CHILD = 'd'.repeat(16);
const T0 = 1_766_000_000_000;

function seededActivity(): ActivityController {
	const activity = new ActivityController();
	const entries: ActivityEntry[] = [
		{ seq: 1, tsMs: T0, kind: 'workspace.file_opened' },
		{ seq: 2, tsMs: T0 + 1_000, kind: 'workspace.saved', outcome: 'ok' },
		{ seq: 3, tsMs: T0 + 2_000, kind: 'workspace.save_failed', outcome: 'error' },
		{ seq: 4, tsMs: T0 + 3_000, kind: 'appearance.theme_changed', outcome: 'ok' }
	];
	activity.entries = entries;
	return activity;
}

function rawTraces() {
	return {
		enabled: true,
		persistence: 'sqlite_sample',
		boot_id: TRACE,
		generated_at_ms: T0 + 60_000,
		traces: [
			{
				trace_id: TRACE,
				boot_id: TRACE,
				start_at_ms: T0,
				end_at_ms: T0 + 1_100,
				duration_ms: 1_100,
				outcome: 'provider_error',
				status_code: 'error',
				span_count: 2,
				error_count: 1
			}
		],
		meta: { returned: 1, dropped_traces: 0, pending_traces: 0 },
		limits: {
			retention_ms: 604_800_000,
			max_stored_spans: 20_000,
			max_stored_errors: 5_000,
			max_traces_returned: 100,
			max_errors_returned: 100,
			max_pending_traces: 64
		}
	};
}

function rawDetail() {
	return {
		enabled: true,
		persistence: 'sqlite_sample',
		boot_id: TRACE,
		generated_at_ms: T0 + 60_000,
		trace_id: TRACE,
		baggage: { 'ui.area': 'chat' },
		spans: [
			{
				span_id: ROOT,
				parent_span_id: null,
				name: 'chat.turn',
				kind: 'server',
				start_at_ms: T0,
				end_at_ms: T0 + 1_100,
				duration_ms: 1_100,
				status_code: 'error',
				status_code_detail: 'provider_error',
				outcome: 'provider_error',
				baggage: {}
			},
			{
				span_id: CHILD,
				parent_span_id: ROOT,
				name: 'provider.run',
				kind: 'client',
				start_at_ms: T0 + 100,
				end_at_ms: T0 + 1_050,
				duration_ms: 950,
				status_code: 'error',
				status_code_detail: 'provider_error',
				outcome: 'provider_error',
				baggage: {}
			}
		],
		errors: [],
		meta: { returned: 2, dropped_traces: 0, pending_traces: 0 },
		limits: rawTraces().limits
	};
}

describe('parseSgrSegments', () => {
	it('maps bold and standard colours to sanitized segments', () => {
		const segments = parseSgrSegments('\u001b[1;31mfailed\u001b[0m plain');
		expect(segments).toHaveLength(2);
		expect(segments[0].text).toBe('failed');
		expect(segments[0].bold).toBe(true);
		expect(segments[0].fg).toBe('#b3261e');
		expect(segments[1]).toMatchObject({ text: ' plain', fg: null, bold: false });
	});

	it('renders cyan SGR codes as the default foreground (zero-cyan)', () => {
		const segments = parseSgrSegments('\u001b[36mcyan-ish\u001b[96mbright\u001b[0m');
		expect(segments.map((s) => s.text).join('')).toBe('cyan-ishbright');
		expect(segments.every((s) => s.fg === null)).toBe(true);
	});

	it('keeps allowed truecolor and drops banned-hue truecolor to default', () => {
		const amber = parseSgrSegments('\u001b[38;2;217;119;6mnote\u001b[0m');
		expect(amber[0].fg).toBe('#d97706');
		expect(isBannedHueHex('#d97706')).toBe(false);
		const teal = parseSgrSegments('\u001b[38;2;0;170;170mnote\u001b[0m');
		expect(teal[0].fg).toBeNull();
	});

	it('strips OSC hyperlinks, non-SGR CSI, and other escapes', () => {
		const linked = parseSgrSegments('\u001b]8;;https://example.invalid\u0007link\u001b]8;;\u0007');
		expect(linked.map((s) => s.text).join('')).toBe('link');
		const cursored = parseSgrSegments('a\u001b[2K\u001b[1A b\u001b(Bc');
		expect(cursored.map((s) => s.text).join('')).toBe('a bc');
	});

	it('consumes background and 256-colour forms without applying them', () => {
		const segments = parseSgrSegments('\u001b[48;2;10;20;30;38;5;196mx\u001b[0m');
		expect(segments).toHaveLength(1);
		expect(segments[0].text).toBe('x');
		expect(segments[0].fg).toBeNull();
	});

	it('tolerates split and malformed sequences and bounds the output', () => {
		expect(
			parseSgrSegments('ok\u001b[31')
				.map((s) => s.text)
				.join('')
		).toBe('ok');
		expect(
			parseSgrSegments('ok\u001b')
				.map((s) => s.text)
				.join('')
		).toBe('ok');
		expect(
			parseSgrSegments('\u001b[999mplain')
				.map((s) => s.text)
				.join('')
		).toBe('plain');
		let noisy = '';
		for (let i = 0; i < 200; i += 1) noisy += `\u001b[3${i % 8}mchunk${i} `;
		const segments = parseSgrSegments(noisy);
		expect(segments.length).toBeLessThanOrEqual(MAX_ANSI_SEGMENTS);
		expect(segments.every((s) => s.fg === null || !isBannedHueHex(s.fg))).toBe(true);
	});

	it('drops carriage returns and keeps text as text (never HTML)', () => {
		const segments = parseSgrSegments('a\rb <script>alert(1)</script>');
		expect(segments.map((s) => s.text).join('')).toBe('ab <script>alert(1)</script>');
	});
});

describe('pipeline example stream', () => {
	it('is a bounded labelled set with trace-level lines and sample errors', () => {
		const records = pipelineExampleRecords(T0);
		expect(records.length).toBeGreaterThan(0);
		expect(records.length).toBeLessThanOrEqual(32);
		expect(records.some((r) => r.level === 'trace')).toBe(true);
		expect(
			records.every(
				(r) => r.traceId === PIPELINE_EXAMPLE_TRACE_A || r.traceId === PIPELINE_EXAMPLE_TRACE_B
			)
		).toBe(true);
		for (const record of records) {
			expect(plainLogLine(record)).not.toContain('\u001b');
			for (const segment of record.segments) {
				expect(segment.fg === null || !isBannedHueHex(segment.fg)).toBe(true);
			}
		}
		const errors = pipelineExampleErrors(records);
		expect(errors.map((e) => e.code)).toEqual(['provider_error', 'timeout']);
	});
});

describe('local diagnostics derivations', () => {
	it('summarizes operations newest-first with local trace labels', () => {
		const activity = seededActivity();
		const summaries = localTraceSummaries(activity.entries);
		expect(summaries.map((s) => s.seq)).toEqual([4, 3, 2, 1]);
		expect(summaries[0].traceId).toBe(localTraceId(4));
		expect(summaries[0].traceId).not.toMatch(/^[0-9a-f]{32}$/);
		expect(summaries[2].outcomeLabel).toBe('OK');
	});

	it('derives a single instant span with no recorded duration', () => {
		const activity = seededActivity();
		const detail = localTraceDetail(activity.entries[2]);
		expect(detail.traceId).toBe(localTraceId(3));
		expect(detail.spans).toHaveLength(1);
		expect(detail.spans[0].name).toBe('workspace.save_failed');
		expect(detail.spans[0].statusCode).toBe('error');
		expect(spanBars(detail.spans)[0].widthPct).toBe(1);
	});

	it('selects only error-level entries and counts by kind and level', () => {
		const activity = seededActivity();
		expect(localErrorRows(activity.entries).map((r) => r.seq)).toEqual([3]);
		const counts = localActivityCounts(activity.entries);
		expect(counts.total).toBe(4);
		expect(counts.byKind.find((r) => r.kind === 'workspace.saved')?.count).toBe(1);
		expect(counts.byLevel.find((r) => r.level === 'error')?.count).toBe(1);
		expect(counts.byLevel.find((r) => r.level === 'info')?.count).toBe(2);
	});
});

describe('DiagnosticsDock (static)', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	function throwingFetch() {
		return vi.fn(async () => {
			throw new Error('static dock must not fetch');
		});
	}

	it('shows local activity and the labelled example log without any network calls', async () => {
		const logFetch = throwingFetch();
		const logs = new LogsController({ fetchFn: logFetch as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		const activity = seededActivity();
		const exampleRecords = pipelineExampleRecords(T0);
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'logs',
				mode: 'static',
				logs,
				metrics,
				diagnostics,
				activity,
				exampleRecords
			}
		});

		expect(screen.getByRole('heading', { name: 'Diagnostics' })).toBeTruthy();
		for (const name of ['Logs', 'Traces', 'Metrics', 'Errors']) {
			expect(screen.getByRole('tab', { name })).toBeTruthy();
		}
		// Real local activity and the labelled example are both present.
		expect(screen.getAllByText('File saved').length).toBeGreaterThan(0);
		expect(screen.getByText('Example pipeline log')).toBeTruthy();
		expect(screen.getByText(/ready/)).toBeTruthy();
		expect(screen.getByText(/Nothing runs, no command is sent/)).toBeTruthy();

		// Static panels derive locally: switching tabs makes no requests.
		await fireEvent.click(screen.getByRole('tab', { name: 'Traces' }));
		expect(await screen.findAllByText('File save failed')).toBeTruthy();
		await fireEvent.click(screen.getByRole('tab', { name: 'Metrics' }));
		expect(screen.getByText('By action')).toBeTruthy();
		expect(logFetch).not.toHaveBeenCalled();
	});

	it('drills into a local trace with an honest point-in-time waterfall and linked record', async () => {
		const logs = new LogsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'traces',
				mode: 'static',
				logs,
				metrics,
				diagnostics,
				activity: seededActivity(),
				exampleRecords: pipelineExampleRecords(T0)
			}
		});

		const row = screen.getByRole('button', { name: `View local trace ${localTraceId(3)}` });
		await fireEvent.click(row);
		expect(await screen.findByText('Not recorded')).toBeTruthy();
		expect(screen.getByText('Linked local log record')).toBeTruthy();
		expect(screen.getByText(/ERROR File save failed Error/)).toBeTruthy();
	});

	it('jumps from a sample error to its example trace in the example log', async () => {
		const logs = new LogsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'errors',
				mode: 'static',
				logs,
				metrics,
				diagnostics,
				activity: seededActivity(),
				exampleRecords: pipelineExampleRecords(T0)
			}
		});

		// Real local error plus labelled sample errors. (Inactive tab
		// panels stay in the DOM hidden, so duplicated labels use getAllByText.)
		expect(screen.getAllByText('File save failed').length).toBeGreaterThan(0);
		expect(screen.getByText('Example pipeline errors')).toBeTruthy();
		expect(screen.getByText('provider_error')).toBeTruthy();

		await fireEvent.click(
			screen.getByRole('button', {
				name: `Show example trace ${PIPELINE_EXAMPLE_TRACE_A} in the example log`
			})
		);
		expect(screen.getByRole('tab', { name: 'Logs' }).getAttribute('aria-selected')).toBe('true');
		const example = document.querySelector('#pipeline-example-log-view');
		expect(example?.textContent).toContain('sample provider failure');
		expect(example?.textContent).not.toContain('sample timed out');
	});

	it('has no axe violations', async () => {
		const logs = new LogsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'logs',
				mode: 'static',
				logs,
				metrics,
				diagnostics,
				activity: seededActivity(),
				exampleRecords: pipelineExampleRecords(T0)
			}
		});
		const dock = document.querySelector('[data-vael-part="diagnostics-dock"]');
		expect(dock).toBeTruthy();
		const results = await axe(dock as Element);
		expect(results.violations).toEqual([]);
	});

	it('lets a nested Select dismiss on Escape before the dock closes', async () => {
		const logs = new LogsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		render(TraceDockHarness, {
			props: { logs, metrics, diagnostics, activity: seededActivity() }
		});
		const trigger = screen.getByLabelText(/Show minimum example log level/);
		await fireEvent.click(trigger);
		await vi.waitFor(() =>
			expect(
				document.querySelector('[data-slot="select-content"]')?.getAttribute('data-state')
			).toBe('open')
		);
		// First Escape dismisses only the select (native bits layering);
		// the sheet stays open. One physical press = exactly one event at
		// every phase: no synthetic redispatch, no duplicate delivery.
		await fireEvent.keyDown(document.activeElement ?? trigger, { key: 'Escape' });
		await vi.waitFor(() =>
			expect(document.querySelector('[data-slot="select-content"]')).toBeNull()
		);
		expect(screen.getByLabelText('dock open').textContent).toBe('true');
		expect(screen.getByLabelText('window escapes').textContent).toBe('1');
		expect(screen.getByLabelText('capture escapes').textContent).toBe('1');
		expect(screen.getByLabelText('document escapes').textContent).toBe('1');
		// Second Escape closes the sheet itself via the bits Dialog layer.
		await fireEvent.keyDown(screen.getByLabelText('Filter activity'), { key: 'Escape' });
		expect(screen.getByLabelText('dock open').textContent).toBe('false');
		expect(screen.getByLabelText('window escapes').textContent).toBe('2');
		expect(screen.getByLabelText('capture escapes').textContent).toBe('2');
		expect(screen.getByLabelText('document escapes').textContent).toBe('2');
	});

	it('closes on Escape inside the dock with exactly one event per phase', async () => {
		const logs = new LogsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const metrics = new MetricsController({ fetchFn: throwingFetch() as unknown as typeof fetch });
		const diagnostics = new DiagnosticsController({
			fetchFn: throwingFetch() as unknown as typeof fetch
		});
		render(TraceDockHarness, {
			props: { logs, metrics, diagnostics, activity: seededActivity() }
		});
		expect(screen.getByLabelText('dock open').textContent).toBe('true');
		await fireEvent.keyDown(screen.getByLabelText('Filter activity'), { key: 'Escape' });
		expect(screen.getByLabelText('dock open').textContent).toBe('false');
		expect(screen.getByLabelText('window escapes').textContent).toBe('1');
		expect(screen.getByLabelText('capture escapes').textContent).toBe('1');
		expect(screen.getByLabelText('document escapes').textContent).toBe('1');
	});
});

describe('DiagnosticsDock (server)', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	function okJson(body: unknown): Response {
		return {
			ok: true,
			status: 200,
			headers: new Headers(),
			body: null,
			json: async () => body
		} as unknown as Response;
	}

	it('links log records to a trace by exact trace id only', async () => {
		const logs = new LogsController({
			fetchFn: vi.fn(
				async () =>
					({
						ok: false,
						status: 404,
						headers: new Headers(),
						body: null,
						json: async () => ({ error: { code: 'not_found', message: 'Not found.' } })
					}) as unknown as Response
			) as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		logs.entries = [
			{
				type: 'log',
				id: 'log-1',
				record: {
					seq: 1,
					tsMs: T0 + 10,
					level: 'error',
					target: 'vaelstan_server::provider',
					message: 'Linked server line',
					fields: { outcome: 'provider_error' },
					traceId: TRACE,
					segments: [
						{ text: 'Linked server line', fg: null, bold: false, dim: false, italic: false }
					],
					line: 'ERROR provider Linked server line'
				}
			},
			{
				type: 'log',
				id: 'log-2',
				record: {
					seq: 2,
					tsMs: T0 + 20,
					level: 'info',
					target: 'vaelstan_server::provider',
					message: 'Unrelated server line',
					fields: {},
					traceId: 'c'.repeat(32),
					segments: [
						{ text: 'Unrelated server line', fg: null, bold: false, dim: false, italic: false }
					],
					line: 'INFO provider Unrelated server line'
				}
			}
		];

		const diagnostics = new DiagnosticsController({
			fetchFn: vi.fn(async (url: unknown) => {
				const target = String(url);
				if (target.includes('/observability/session')) return okJson({ ok: true });
				if (target.includes(`/traces/${TRACE}`)) return okJson(rawDetail());
				if (target.includes('/observability/traces')) return okJson(rawTraces());
				throw new Error(`unexpected fetch ${target}`);
			}) as unknown as typeof fetch
		});
		diagnostics.traces = parseTracesPayload(rawTraces());
		diagnostics.tracesStatus = 'ready';

		const metrics = new MetricsController({
			fetchFn: vi.fn(async () => okJson({})) as unknown as typeof fetch
		});
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'traces',
				mode: 'server',
				logs,
				metrics,
				diagnostics,
				activity: seededActivity()
			}
		});

		await fireEvent.click(screen.getByRole('button', { name: `View trace ${TRACE.slice(0, 8)}` }));
		expect(await screen.findAllByText('chat.turn')).toBeTruthy();
		const linked = await screen.findByRole('table', { name: 'Linked log records' });
		expect(within(linked).getByText(/Linked server line/)).toBeTruthy();
		expect(linked.textContent).not.toContain('Unrelated server line');
	});

	function heldStream() {
		let controller: ReadableStreamDefaultController<Uint8Array> | null = null;
		const stream = new ReadableStream<Uint8Array>({
			start(c) {
				controller = c;
			}
		});
		return {
			stream,
			enqueue(text: string) {
				try {
					controller?.enqueue(new TextEncoder().encode(text));
				} catch {
					// Stream cancelled after final release: enqueue is a no-op here.
				}
			}
		};
	}

	function logEvent(seq: number, message: string): string {
		const payload = {
			seq,
			ts_ms: T0 + seq * 10,
			level: 'info',
			target: 'vaelstan_server::provider',
			message,
			fields: {},
			trace_id: null,
			segments: [{ text: message, fg: null, bold: false, dim: false, italic: false }],
			line: `INFO vaelstan_server::provider ${message}`
		};
		return `event: log\ndata: ${JSON.stringify(payload)}\n\n`;
	}

	const helloEvent =
		'event: hello\ndata: {"kind":"hello","boot_id":"' +
		'b'.repeat(32) +
		'","oldest_seq":1,"latest_seq":0,"capture_level":"info","dropped":0}\n\n';

	function rawErrorsPayload() {
		return {
			enabled: true,
			persistence: 'sqlite_sample',
			boot_id: TRACE,
			generated_at_ms: T0 + 60_000,
			errors: [
				{
					id: 7,
					at_ms: T0 + 1_100,
					boot_id: TRACE,
					code: 'provider_error',
					message: 'The provider failed.',
					route: '/api/chat/turns',
					trace_id: TRACE,
					span_id: ROOT
				}
			],
			meta: { returned: 1, dropped_traces: 0, pending_traces: 0 },
			limits: rawTraces().limits
		};
	}

	function rawMetricsPayload() {
		return {
			enabled: true,
			persistence: 'sqlite_sample',
			boot_id: TRACE,
			generated_at_ms: T0 + 60_000,
			range: '24h',
			range_start_ms: T0 - 3_600_000,
			range_end_ms: T0 + 60_000,
			series: [],
			meta: {
				series_count: 0,
				points_returned: 0,
				truncated: false,
				dropped_measurements: 0,
				dropped_flush_batches: 0,
				flush_errors: 0,
				pending_series: 0
			},
			limits: {
				retention_ms: 604_800_000,
				max_stored_points: 100_000,
				max_series: 512,
				max_series_per_instrument: 64,
				max_points_returned: 5_000,
				flush_interval_secs: 5,
				histogram_bounds_ms: [5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000]
			}
		};
	}

	it('loads each server tab exactly once, incl. the error-to-trace jump', async () => {
		const counts = { stream: 0, traces: 0, detail: 0, errors: 0, metrics: 0 };
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/observability/session')) return okJson({ ok: true });
			if (target.includes('/observability/status'))
				return okJson({ boot_id: 'b'.repeat(32), capture_level: 'info' });
			if (target.includes('/logs/stream')) {
				counts.stream += 1;
				return {
					ok: true,
					status: 200,
					headers: new Headers(),
					body: heldStream().stream
				} as unknown as Response;
			}
			if (target.includes(`/traces/${TRACE}`)) {
				counts.detail += 1;
				return okJson(rawDetail());
			}
			if (target.includes('/observability/traces')) {
				counts.traces += 1;
				return okJson(rawTraces());
			}
			if (target.includes('/observability/errors')) {
				counts.errors += 1;
				return okJson(rawErrorsPayload());
			}
			if (target.includes('/observability/metrics')) {
				counts.metrics += 1;
				return okJson(rawMetricsPayload());
			}
			throw new Error(`unexpected fetch ${target}`);
		});
		const shared = fetchFn as unknown as typeof fetch;
		const logs = new LogsController({ fetchFn: shared, sleepFn: async () => undefined });
		const diagnostics = new DiagnosticsController({ fetchFn: shared });
		const metrics = new MetricsController({ fetchFn: shared });
		render(DiagnosticsDock, {
			props: {
				open: true,
				tab: 'logs',
				mode: 'server',
				logs,
				metrics,
				diagnostics,
				activity: seededActivity()
			}
		});
		await vi.waitFor(() => expect(counts.stream).toBe(1));

		await fireEvent.click(screen.getByRole('tab', { name: 'Traces' }));
		await vi.waitFor(() => expect(counts.traces).toBe(1));
		expect(counts.errors + counts.metrics + counts.detail).toBe(0);

		await fireEvent.click(screen.getByRole('tab', { name: 'Errors' }));
		await vi.waitFor(() => expect(counts.errors).toBe(1));
		expect(counts.traces).toBe(1);

		// Error -> trace jump: one more list load (tab switch) + one detail.
		// (Inactive tab panels stay in the DOM, so pick the button in the
		// active tabpanel.)
		const jumpName = `View trace ${TRACE.slice(0, 8)}`;
		const inActivePanel = () =>
			screen
				.getAllByRole('button', { name: jumpName, hidden: true })
				.find((b) => b.closest('[role="tabpanel"]')?.getAttribute('data-state') === 'active');
		await vi.waitFor(() => expect(inActivePanel()).toBeTruthy());
		await fireEvent.click(inActivePanel() as HTMLElement);
		await vi.waitFor(() => expect(counts.detail).toBe(1));
		await vi.waitFor(() => expect(counts.traces).toBe(2));
		expect(counts.errors).toBe(1);
		expect(counts.metrics).toBe(0);
		expect(counts.stream).toBe(1);

		await fireEvent.click(screen.getByRole('tab', { name: 'Metrics' }));
		await vi.waitFor(() => expect(counts.metrics).toBe(1));
		expect(counts.stream).toBe(1);
	});

	it('shares one stream between the /logs page and the dock across unmounts', async () => {
		const held: ReturnType<typeof heldStream>[] = [];
		const streamUrls: string[] = [];
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/observability/session')) return okJson({ ok: true });
			if (target.includes('/observability/status'))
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
		const shared = fetchFn as unknown as typeof fetch;
		const logs = new LogsController({ fetchFn: shared, sleepFn: async () => undefined });
		const diagnostics = new DiagnosticsController({ fetchFn: shared });
		const metrics = new MetricsController({ fetchFn: shared });
		const { rerender } = render(StreamOwnershipHarness, {
			props: {
				logs,
				metrics,
				diagnostics,
				activity: seededActivity(),
				showRoute: true,
				dockOpen: true
			}
		});
		await vi.waitFor(() => expect(held.length).toBe(1));
		expect(logs.consumerCount).toBe(2);
		held[0].enqueue(helloEvent);
		held[0].enqueue(logEvent(1, 'first line'));
		await vi.waitFor(() => expect(logs.entries.length).toBe(1));

		// Dock closes over the page: page keeps the shared stream alive.
		await rerender({ dockOpen: false });
		expect(logs.consumerCount).toBe(1);
		held[0].enqueue(logEvent(2, 'page still flowing'));
		await vi.waitFor(() => expect(logs.entries.length).toBe(2));
		expect(held.length).toBe(1);

		// Reopen the dock, then unmount the page: dock keeps it alive.
		await rerender({ dockOpen: true });
		expect(logs.consumerCount).toBe(2);
		await rerender({ showRoute: false });
		expect(logs.consumerCount).toBe(1);
		held[0].enqueue(logEvent(3, 'dock still flowing'));
		await vi.waitFor(() => expect(logs.entries.length).toBe(3));
		expect(held.length).toBe(1);

		// Last consumer leaves: stream stops; reopening resumes by cursor.
		await rerender({ dockOpen: false });
		await vi.waitFor(() => expect(logs.status).toBe('idle'));
		await rerender({ dockOpen: true });
		await vi.waitFor(() => expect(held.length).toBe(2));
		expect(streamUrls[1]).toContain('after=3');
		held[1].enqueue(logEvent(3, 'replayed duplicate'));
		held[1].enqueue(logEvent(4, 'resumed line'));
		await vi.waitFor(() => expect(logs.entries.length).toBe(4));
		const seqs = logs.entries.map((e) => (e.type === 'log' ? e.record.seq : -1));
		expect(seqs).toEqual([1, 2, 3, 4]);
	});

	it('dismisses portalled select and menu before the sheet, page intact', async () => {
		const held: ReturnType<typeof heldStream>[] = [];
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/observability/session')) return okJson({ ok: true });
			if (target.includes('/observability/status'))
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
		const shared = fetchFn as unknown as typeof fetch;
		const logs = new LogsController({ fetchFn: shared, sleepFn: async () => undefined });
		const diagnostics = new DiagnosticsController({ fetchFn: shared });
		const metrics = new MetricsController({ fetchFn: shared });
		const { rerender } = render(StreamOwnershipHarness, {
			props: {
				logs,
				metrics,
				diagnostics,
				activity: seededActivity(),
				showRoute: true,
				dockOpen: true
			}
		});
		await vi.waitFor(() => expect(held.length).toBe(1));
		expect(logs.consumerCount).toBe(2);
		const dockEl = document.querySelector('[data-vael-part="diagnostics-dock"]') as HTMLElement;
		expect(dockEl).toBeTruthy();

		// Portalled Select over both surfaces: one Escape closes only it.
		await fireEvent.click(within(dockEl).getByLabelText(/Show minimum severity/));
		await vi.waitFor(() =>
			expect(
				document.querySelector('[data-slot="select-content"]')?.getAttribute('data-state')
			).toBe('open')
		);
		await fireEvent.keyDown(document.activeElement ?? dockEl, { key: 'Escape' });
		await vi.waitFor(() =>
			expect(document.querySelector('[data-slot="select-content"]')).toBeNull()
		);
		expect(document.querySelector('[data-vael-part="diagnostics-dock"]')).toBeTruthy();
		expect(document.querySelectorAll('[data-vael-part="logs"]')).toHaveLength(2);
		expect(logs.consumerCount).toBe(2);

		// Next Escape closes the sheet only; the /logs page surface remains.
		// (Both LogDocks share element ids, so query the input directly.)
		await fireEvent.keyDown(dockEl.querySelector('input#log-filter') as HTMLElement, {
			key: 'Escape'
		});
		await vi.waitFor(() => expect(logs.consumerCount).toBe(1));
		await vi.waitFor(() =>
			expect(
				document.querySelector('[data-vael-part="diagnostics-dock"]')?.getAttribute('data-state')
			).not.toBe('open')
		);
		// Page surface intact (first match in document order is the page's,
		// outside the sheet; the sheet's own exit animation may still be
		// mounted in jsdom, so presence is asserted on the page instance).
		const pageFilter = document.querySelector('input#log-filter');
		expect(pageFilter).toBeTruthy();
		expect(pageFilter?.closest('[data-vael-part="diagnostics-dock"]')).toBeNull();

		// Reopen: the dock More menu layers the same way.
		await rerender({ showRoute: true, dockOpen: true });
		const dockEl2 = document.querySelector('[data-vael-part="diagnostics-dock"]') as HTMLElement;
		await fireEvent.click(within(dockEl2).getByRole('button', { name: /More/ }));
		await vi.waitFor(() =>
			expect(
				document.querySelector('[data-slot="dropdown-menu-content"]')?.getAttribute('data-state')
			).toBe('open')
		);
		await fireEvent.keyDown(document.activeElement ?? dockEl2, { key: 'Escape' });
		await vi.waitFor(() =>
			expect(document.querySelector('[data-slot="dropdown-menu-content"]')).toBeNull()
		);
		expect(document.querySelector('[data-vael-part="diagnostics-dock"]')).toBeTruthy();
		await fireEvent.keyDown(dockEl2.querySelector('input#log-filter') as HTMLElement, {
			key: 'Escape'
		});
		await vi.waitFor(() => expect(logs.consumerCount).toBe(1));
		expect(held.length).toBe(1);
	});
});
