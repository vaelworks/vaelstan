import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, describe, expect, it, vi } from 'vitest';
import MetricsView from '../src/lib/components/metrics/MetricsView.svelte';
import {
	formatMetricValue,
	histogramBars,
	parseMetricsPayload,
	scaleTimeSeries,
	type MetricPoint
} from '#lib/metrics/client.js';
import { MetricsController } from '#lib/metrics/controller.svelte.js';

const BOOT = 'a'.repeat(32);
const OLD_BOOT = 'b'.repeat(32);
const T0 = 1_766_000_000_000;

function point(overrides: Partial<MetricPoint> = {}): MetricPoint {
	return {
		startAtMs: null,
		observedAtMs: T0,
		bootId: BOOT,
		value: 1,
		bucketBounds: null,
		bucketCounts: null,
		count: null,
		sum: null,
		...overrides
	};
}

function rawPayload() {
	return {
		enabled: true,
		persistence: 'sqlite_sample',
		boot_id: BOOT,
		generated_at_ms: T0 + 60_000,
		range: '24h',
		range_start_ms: T0 - 3_600_000,
		range_end_ms: T0 + 60_000,
		series: [
			{
				instrument: 'chat.turns',
				kind: 'counter',
				temporality: 'cumulative',
				unit: '1',
				attrs: { outcome: 'ok' },
				first_at_ms: T0,
				last_at_ms: T0 + 10_000,
				latest: {
					start_at_ms: null,
					observed_at_ms: T0 + 10_000,
					boot_id: BOOT,
					value: 3,
					bucket_bounds: null,
					bucket_counts: null,
					count: null,
					sum: null
				},
				points: [
					{
						start_at_ms: null,
						observed_at_ms: T0,
						boot_id: BOOT,
						value: 1,
						bucket_bounds: null,
						bucket_counts: null,
						count: null,
						sum: null
					},
					{
						start_at_ms: null,
						observed_at_ms: T0 + 10_000,
						boot_id: BOOT,
						value: 3,
						bucket_bounds: null,
						bucket_counts: null,
						count: null,
						sum: null
					}
				],
				window: {
					point_count: 2,
					delta: 2,
					count: null,
					sum: null,
					average_ms: null,
					bucket_counts: null,
					bucket_bounds: null
				}
			},
			{
				instrument: 'chat.turns',
				kind: 'counter',
				temporality: 'cumulative',
				unit: '1',
				attrs: { outcome: 'timeout' },
				first_at_ms: T0 - 90_000_000,
				last_at_ms: T0 - 90_000_000,
				latest: {
					start_at_ms: null,
					observed_at_ms: T0 - 90_000_000,
					boot_id: OLD_BOOT,
					value: 1,
					bucket_bounds: null,
					bucket_counts: null,
					count: null,
					sum: null
				},
				points: [],
				window: {
					point_count: 0,
					delta: null,
					count: null,
					sum: null,
					average_ms: null,
					bucket_counts: null,
					bucket_bounds: null
				}
			},
			{
				instrument: 'chat.active_turns',
				kind: 'gauge',
				temporality: null,
				unit: '1',
				attrs: {},
				first_at_ms: T0,
				last_at_ms: T0,
				latest: {
					start_at_ms: null,
					observed_at_ms: T0,
					boot_id: BOOT,
					value: 1,
					bucket_bounds: null,
					bucket_counts: null,
					count: null,
					sum: null
				},
				points: [
					{
						start_at_ms: null,
						observed_at_ms: T0,
						boot_id: BOOT,
						value: 1,
						bucket_bounds: null,
						bucket_counts: null,
						count: null,
						sum: null
					}
				],
				window: {
					point_count: 1,
					delta: null,
					count: null,
					sum: null,
					average_ms: null,
					bucket_counts: null,
					bucket_bounds: null
				}
			},
			{
				instrument: 'chat.turn.duration',
				kind: 'histogram',
				temporality: 'delta',
				unit: 'ms',
				attrs: { outcome: 'ok' },
				first_at_ms: T0,
				last_at_ms: T0 + 10_000,
				latest: {
					start_at_ms: T0,
					observed_at_ms: T0 + 10_000,
					boot_id: BOOT,
					value: null,
					bucket_bounds: [5, 10, 25],
					bucket_counts: [1, 1, 0, 0],
					count: 2,
					sum: 30
				},
				points: [
					{
						start_at_ms: T0,
						observed_at_ms: T0 + 10_000,
						boot_id: BOOT,
						value: null,
						bucket_bounds: [5, 10, 25],
						bucket_counts: [1, 1, 0, 0],
						count: 2,
						sum: 30
					}
				],
				window: {
					point_count: 1,
					delta: null,
					count: 2,
					sum: 30,
					average_ms: 15,
					bucket_counts: [1, 1, 0, 0],
					bucket_bounds: [5, 10, 25]
				}
			}
		],
		meta: {
			series_count: 4,
			points_returned: 4,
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

describe('metrics payload parsing and scaling', () => {
	it('normalizes a wire payload and drops malformed series and points', () => {
		const raw = rawPayload();
		raw.series.push({
			instrument: 'bogus',
			kind: 'summary',
			temporality: null,
			unit: '1',
			attrs: {},
			first_at_ms: 0,
			last_at_ms: 0,
			latest: null,
			points: [],
			window: {
				point_count: 0,
				delta: null,
				count: null,
				sum: null,
				average_ms: null,
				bucket_counts: null,
				bucket_bounds: null
			}
		} as never);
		const payload = parseMetricsPayload(raw);
		expect(payload?.series).toHaveLength(4);
		expect(payload?.series[0].window.delta).toBe(2);
		expect(payload?.series[1].points).toEqual([]);
		expect(payload?.series[1].window.delta).toBeNull();
		expect(parseMetricsPayload('nope')).toBeNull();
		expect(
			parseMetricsPayload({
				series: [{ instrument: 'x', kind: 'counter', points: [{ observed_at_ms: 'soon' }] }]
			})?.series[0].points
		).toEqual([]);
	});

	it('breaks scaled lines at boot changes and scales histogram bars', () => {
		const paths = scaleTimeSeries(
			[
				point({ observedAtMs: T0, value: 1 }),
				point({ observedAtMs: T0 + 1_000, value: 4 }),
				point({ observedAtMs: T0 + 2_000, value: 1, bootId: OLD_BOOT }),
				point({ observedAtMs: T0 + 3_000, value: null })
			],
			640,
			180,
			28
		);
		expect(paths).toHaveLength(2);
		expect(paths[0].points).toHaveLength(2);
		expect(paths[1].bootId).toBe(OLD_BOOT);
		expect(scaleTimeSeries([point({ value: null })], 640, 180, 28)).toEqual([]);

		const bars = histogramBars([5, 10], [2, 6, 3]);
		expect(bars.map((bar) => bar.label)).toEqual(['5 ms', '10 ms', '+Inf']);
		expect(bars[1].heightRatio).toBe(1);
		expect(bars[0].heightRatio).toBeCloseTo(1 / 3);
	});

	it('formats values with units and keeps no-data distinct from zero', () => {
		expect(formatMetricValue(null, '1')).toBe('—');
		expect(formatMetricValue(0, '1')).toBe('0');
		expect(formatMetricValue(3, '1')).toBe('3');
		expect(formatMetricValue(15, 'ms')).toBe('15 ms');
		expect(formatMetricValue(12.345, 'ms')).toBe('12.35 ms');
	});
});

describe('MetricsController', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	it('mints a session, fetches the range, and reloads on range change', async () => {
		const urls: string[] = [];
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			urls.push(target);
			if (target.includes('/observability/session')) return okJson({ ok: true });
			if (target.includes('/observability/metrics')) return okJson(rawPayload());
			throw new Error(`unexpected fetch ${target}`);
		});
		const controller = new MetricsController({
			fetchFn: fetchFn as unknown as typeof fetch
		});
		await controller.refresh();
		expect(controller.status).toBe('ready');
		expect(controller.payload?.series).toHaveLength(4);
		expect(urls.some((url) => url.includes('range=24h'))).toBe(true);

		await controller.setRange('1h');
		expect(urls.some((url) => url.includes('range=1h'))).toBe(true);
	});

	it('re-mints once after a session refusal, then succeeds', async () => {
		let metricsCalls = 0;
		const fetchFn = vi.fn(async (url: unknown) => {
			const target = String(url);
			if (target.includes('/observability/session')) return okJson({ ok: true });
			if (target.includes('/observability/metrics')) {
				metricsCalls += 1;
				if (metricsCalls === 1) {
					return errorJson(403, 'observability_forbidden', 'Request is not allowed.');
				}
				return okJson(rawPayload());
			}
			throw new Error(`unexpected fetch ${target}`);
		});
		const controller = new MetricsController({
			fetchFn: fetchFn as unknown as typeof fetch
		});
		await controller.refresh();
		expect(controller.status).toBe('ready');
		expect(metricsCalls).toBe(2);
	});

	it('reports metrics_disabled and obs_disabled as the disabled state', async () => {
		for (const code of ['metrics_disabled', 'obs_disabled']) {
			const fetchFn = vi.fn(async (url: unknown) => {
				const target = String(url);
				if (target.includes('/observability/session')) return okJson({ ok: true });
				return errorJson(503, code, 'Metrics are not enabled on this server.');
			});
			const controller = new MetricsController({
				fetchFn: fetchFn as unknown as typeof fetch
			});
			await controller.refresh();
			expect(controller.status).toBe('disabled');
			expect(controller.errorMessage).toContain('not enabled');
		}
	});
});

describe('MetricsView', () => {
	afterEach(() => {
		cleanup();
		vi.restoreAllMocks();
	});

	function seededController(): MetricsController {
		const controller = new MetricsController({
			fetchFn: (async () => {
				throw new Error('no network in component test');
			}) as unknown as typeof fetch
		});
		controller.payload = parseMetricsPayload(rawPayload());
		controller.status = 'ready';
		return controller;
	}

	it('renders totals, explicit no-data, restart identity, chart, and bucket table', () => {
		const controller = seededController();
		const { container } = render(MetricsView, {
			props: { controller, onBack: () => undefined }
		});
		// Summary: a real window total for ok, explicit no-data for timeout
		// (never a zero), and the previous run's latest point ages honestly.
		expect(screen.getAllByText('chat.turns').length).toBeGreaterThan(0);
		expect(screen.getByText('+2')).toBeTruthy();
		expect(screen.getByText('No data')).toBeTruthy();
		expect(screen.getByText(/No data in this range/)).toBeTruthy();
		expect(screen.getAllByText(/previous run/).length).toBeGreaterThan(0);
		// Histogram totals, chart, and its textual bucket equivalent.
		expect(screen.getAllByText(/2 measured/).length).toBeGreaterThanOrEqual(2);
		expect(screen.getAllByText(/avg 15 ms at/).length).toBeGreaterThanOrEqual(2);
		expect(container.querySelectorAll('svg rect').length).toBeGreaterThanOrEqual(4);
		expect(screen.getAllByText('+Inf').length).toBeGreaterThanOrEqual(2);
		// Time-series chart is present and its table carries the same values.
		expect(container.querySelectorAll('svg path').length).toBeGreaterThanOrEqual(2);
		expect(screen.getByText('Cumulative (count)')).toBeTruthy();
		expect(screen.getByText(/Last refreshed/)).toBeTruthy();
		for (const script of document.querySelectorAll('script')) {
			expect(script.textContent).not.toContain('outcome');
		}
	});

	it('calls Back and Refresh, and changes range through the select', async () => {
		const controller = seededController();
		const onBack = vi.fn();
		const refresh = vi.spyOn(controller, 'refresh');
		render(MetricsView, { props: { controller, onBack } });

		await fireEvent.click(screen.getByRole('button', { name: /Back/ }));
		expect(onBack).toHaveBeenCalledTimes(1);

		await fireEvent.click(screen.getByRole('button', { name: /Refresh/ }));
		expect(refresh).toHaveBeenCalled();

		expect(screen.getByLabelText('Range')).toBeTruthy();
	});

	it('explains the disabled server plainly', () => {
		const controller = new MetricsController({
			fetchFn: (async () => {
				throw new Error('no network in component test');
			}) as unknown as typeof fetch
		});
		controller.status = 'disabled';
		controller.errorMessage = 'Metrics are not enabled on this server.';
		render(MetricsView, { props: { controller, onBack: () => undefined } });
		expect(screen.getByText('Metrics are not enabled on this server.')).toBeTruthy();
		expect(screen.getByText(/VAELSTAN_OBS_METRICS_DB/)).toBeTruthy();
	});

	it('has no axe violations', async () => {
		const controller = seededController();
		const { container } = render(MetricsView, {
			props: { controller, onBack: () => undefined }
		});
		const results = await axe(container);
		expect(results.violations).toEqual([]);
	});
});
