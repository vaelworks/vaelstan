/**
 * Client for the opt-in persisted application metrics
 * (`GET /api/observability/metrics`).
 *
 * The page first mints the same server-issued observability session the log
 * dock uses (same-origin POST, no token exists to send), then reads one
 * bounded window of series. Payloads are validated defensively here:
 * unknown kinds, non-finite numbers, and malformed points degrade to
 * dropped series/points instead of throwing mid-page, and the chart
 * helpers only ever plot numbers that survived validation.
 */

/** Queryable window ranges, longest last (the server's retention bound). */
export type MetricsRange = '1h' | '6h' | '24h' | '7d';

/** Toolbar labels for {@link MetricsRange}. */
export const METRICS_RANGE_OPTIONS: { value: MetricsRange; label: string }[] = [
	{ value: '1h', label: 'Last hour' },
	{ value: '6h', label: 'Last 6 hours' },
	{ value: '24h', label: 'Last 24 hours' },
	{ value: '7d', label: 'Last 7 days' }
];

const METRICS_RANGES = new Set<string>(METRICS_RANGE_OPTIONS.map((option) => option.value));

/** Whether `value` is a supported metrics range. */
export function isMetricsRange(value: unknown): value is MetricsRange {
	return typeof value === 'string' && METRICS_RANGES.has(value);
}

/** Instrument kinds the server can emit. */
export type MetricKind = 'counter' | 'gauge' | 'histogram';

const METRIC_KINDS = new Set<string>(['counter', 'gauge', 'histogram']);

/** One stored datapoint. Histogram points carry buckets; the rest carry `value`. */
export interface MetricPoint {
	startAtMs: number | null;
	observedAtMs: number;
	bootId: string;
	value: number | null;
	bucketBounds: number[] | null;
	bucketCounts: number[] | null;
	count: number | null;
	sum: number | null;
}

/** Server-computed window aggregate. Null totals mean "no data in range". */
export interface MetricWindow {
	pointCount: number;
	delta: number | null;
	count: number | null;
	sum: number | null;
	averageMs: number | null;
	bucketCounts: number[] | null;
	bucketBounds: number[] | null;
}

/** One metric series with its window points and latest overall point. */
export interface MetricSeries {
	instrument: string;
	kind: MetricKind;
	temporality: string | null;
	unit: string;
	attrs: Record<string, string>;
	firstAtMs: number;
	lastAtMs: number;
	latest: MetricPoint | null;
	points: MetricPoint[];
	window: MetricWindow;
}

/** Per-read counters from the server. */
export interface MetricsMeta {
	seriesCount: number;
	pointsReturned: number;
	truncated: boolean;
	droppedMeasurements: number;
	droppedFlushBatches: number;
	flushErrors: number;
	pendingSeries: number;
}

/** Fixed server caps echoed with every payload. */
export interface MetricsLimits {
	retentionMs: number;
	maxStoredPoints: number;
	maxSeries: number;
	maxSeriesPerInstrument: number;
	maxPointsReturned: number;
	flushIntervalSecs: number;
	histogramBoundsMs: number[];
}

/** One metrics read payload, normalized for the page. */
export interface MetricsPayload {
	enabled: boolean;
	persistence: string;
	bootId: string;
	generatedAtMs: number;
	range: MetricsRange;
	rangeStartMs: number;
	rangeEndMs: number;
	series: MetricSeries[];
	meta: MetricsMeta;
	limits: MetricsLimits;
}

/** A failure from a metrics route, with the server's stable code. */
export class MetricsApiError extends Error {
	readonly code: string;

	constructor(code: string, message: string) {
		super(message);
		this.name = 'MetricsApiError';
		this.code = code;
	}
}

function finiteNumber(value: unknown): number | null {
	return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function nonNegativeInt(value: unknown): number {
	const number = finiteNumber(value);
	return number === null || number < 0 ? 0 : Math.floor(number);
}

function numberOrNull(value: unknown): number | null {
	return finiteNumber(value);
}

function numberArrayOrNull(value: unknown): number[] | null {
	if (!Array.isArray(value)) return null;
	const numbers: number[] = [];
	for (const entry of value) {
		const number = finiteNumber(entry);
		if (number === null) return null;
		numbers.push(number);
	}
	return numbers;
}

function parsePoint(input: unknown): MetricPoint | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	const observedAtMs = finiteNumber(raw.observed_at_ms);
	if (observedAtMs === null || observedAtMs < 0) return null;
	const startAtMs = finiteNumber(raw.start_at_ms);
	return {
		startAtMs: startAtMs !== null && startAtMs >= 0 ? startAtMs : null,
		observedAtMs,
		bootId: typeof raw.boot_id === 'string' ? raw.boot_id : '',
		value: numberOrNull(raw.value),
		bucketBounds: numberArrayOrNull(raw.bucket_bounds),
		bucketCounts: numberArrayOrNull(raw.bucket_counts),
		count: numberOrNull(raw.count),
		sum: numberOrNull(raw.sum)
	};
}

function parseWindow(input: unknown): MetricWindow {
	const fallback: MetricWindow = {
		pointCount: 0,
		delta: null,
		count: null,
		sum: null,
		averageMs: null,
		bucketCounts: null,
		bucketBounds: null
	};
	if (input === null || typeof input !== 'object') return fallback;
	const raw = input as Record<string, unknown>;
	return {
		pointCount: nonNegativeInt(raw.point_count),
		delta: numberOrNull(raw.delta),
		count: numberOrNull(raw.count),
		sum: numberOrNull(raw.sum),
		averageMs: numberOrNull(raw.average_ms),
		bucketCounts: numberArrayOrNull(raw.bucket_counts),
		bucketBounds: numberArrayOrNull(raw.bucket_bounds)
	};
}

function parseSeries(input: unknown): MetricSeries | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	if (typeof raw.instrument !== 'string' || raw.instrument === '') return null;
	if (typeof raw.kind !== 'string' || !METRIC_KINDS.has(raw.kind)) return null;
	const attrs: Record<string, string> = {};
	if (raw.attrs !== null && typeof raw.attrs === 'object' && !Array.isArray(raw.attrs)) {
		for (const [key, value] of Object.entries(raw.attrs as Record<string, unknown>)) {
			if (typeof value === 'string') attrs[key] = value;
		}
	}
	const points: MetricPoint[] = [];
	if (Array.isArray(raw.points)) {
		for (const entry of raw.points) {
			const point = parsePoint(entry);
			if (point !== null) points.push(point);
		}
	}
	return {
		instrument: raw.instrument,
		kind: raw.kind as MetricKind,
		temporality: typeof raw.temporality === 'string' ? raw.temporality : null,
		unit: typeof raw.unit === 'string' && raw.unit !== '' ? raw.unit : '1',
		attrs,
		firstAtMs: finiteNumber(raw.first_at_ms) ?? 0,
		lastAtMs: finiteNumber(raw.last_at_ms) ?? 0,
		latest: parsePoint(raw.latest),
		points,
		window: parseWindow(raw.window)
	};
}

/**
 * Normalizes a raw metrics payload. Malformed series/points are dropped;
 * a payload that is not an object at all yields `null` so the caller can
 * surface a plain error instead of rendering guesses.
 */
export function parseMetricsPayload(input: unknown): MetricsPayload | null {
	if (input === null || typeof input !== 'object') return null;
	const raw = input as Record<string, unknown>;
	const series: MetricSeries[] = [];
	if (Array.isArray(raw.series)) {
		for (const entry of raw.series) {
			const parsed = parseSeries(entry);
			if (parsed !== null) series.push(parsed);
		}
	}
	const metaRaw =
		raw.meta !== null && typeof raw.meta === 'object' ? (raw.meta as Record<string, unknown>) : {};
	const limitsRaw =
		raw.limits !== null && typeof raw.limits === 'object'
			? (raw.limits as Record<string, unknown>)
			: {};
	return {
		enabled: raw.enabled === true,
		persistence: typeof raw.persistence === 'string' ? raw.persistence : '',
		bootId: typeof raw.boot_id === 'string' ? raw.boot_id : '',
		generatedAtMs: finiteNumber(raw.generated_at_ms) ?? 0,
		range: isMetricsRange(raw.range) ? raw.range : '24h',
		rangeStartMs: finiteNumber(raw.range_start_ms) ?? 0,
		rangeEndMs: finiteNumber(raw.range_end_ms) ?? 0,
		series,
		meta: {
			seriesCount: nonNegativeInt(metaRaw.series_count),
			pointsReturned: nonNegativeInt(metaRaw.points_returned),
			truncated: metaRaw.truncated === true,
			droppedMeasurements: nonNegativeInt(metaRaw.dropped_measurements),
			droppedFlushBatches: nonNegativeInt(metaRaw.dropped_flush_batches),
			flushErrors: nonNegativeInt(metaRaw.flush_errors),
			pendingSeries: nonNegativeInt(metaRaw.pending_series)
		},
		limits: {
			retentionMs: finiteNumber(limitsRaw.retention_ms) ?? 0,
			maxStoredPoints: finiteNumber(limitsRaw.max_stored_points) ?? 0,
			maxSeries: nonNegativeInt(limitsRaw.max_series),
			maxSeriesPerInstrument: nonNegativeInt(limitsRaw.max_series_per_instrument),
			maxPointsReturned: nonNegativeInt(limitsRaw.max_points_returned),
			flushIntervalSecs: finiteNumber(limitsRaw.flush_interval_secs) ?? 0,
			histogramBoundsMs: numberArrayOrNull(limitsRaw.histogram_bounds_ms) ?? []
		}
	};
}

/** Maps a pre-stream JSON error body onto a MetricsApiError. */
async function metricsError(response: Response): Promise<MetricsApiError> {
	try {
		const body: unknown = await response.json();
		if (body !== null && typeof body === 'object' && 'error' in body) {
			const error = (body as { error: unknown }).error;
			if (error !== null && typeof error === 'object') {
				const code = (error as { code?: unknown }).code;
				const message = (error as { message?: unknown }).message;
				if (typeof code === 'string' && typeof message === 'string') {
					return new MetricsApiError(code, message);
				}
			}
		}
	} catch {
		// Non-JSON error body: fall through to the status-based message.
	}
	return new MetricsApiError(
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

/** Fetches one metrics window (the session cookie must already exist). */
export async function fetchMetrics(
	range: MetricsRange,
	fetchFn: typeof fetch = fetch
): Promise<MetricsPayload> {
	let response: Response;
	try {
		response = await fetchFn(`/api/observability/metrics?range=${range}`, {
			credentials: 'same-origin',
			headers: { Accept: 'application/json' }
		});
	} catch (error) {
		if (isAbortError(error)) throw error;
		throw new MetricsApiError(
			'unreachable',
			'The local metrics server is not reachable. Is `vaelstan-server` running?'
		);
	}
	if (!response.ok) throw await metricsError(response);
	let body: unknown;
	try {
		body = await response.json();
	} catch {
		throw new MetricsApiError('malformed_payload', 'The metrics response was not valid JSON.');
	}
	const payload = parseMetricsPayload(body);
	if (payload === null) {
		throw new MetricsApiError('malformed_payload', 'The metrics response was not understood.');
	}
	return payload;
}

/** `HH:MM:SS` local time for a unix-ms timestamp (empty when invalid). */
export function formatMetricsTime(tsMs: number): string {
	if (!Number.isFinite(tsMs) || tsMs <= 0) return '';
	const date = new Date(tsMs);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** `MM-DD HH:MM` local time for axis/table labels (empty when invalid). */
export function formatMetricsDayTime(tsMs: number): string {
	if (!Number.isFinite(tsMs) || tsMs <= 0) return '';
	const date = new Date(tsMs);
	const pad = (n: number) => String(n).padStart(2, '0');
	return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/**
 * Formats a metric value with its unit. Integers render as integers;
 * fractional values keep up to two decimals with trailing zeros trimmed.
 * `null` (no data) renders as an em dash — never as a zero.
 */
export function formatMetricValue(value: number | null, unit: string): string {
	if (value === null || !Number.isFinite(value)) return '—';
	const rounded = Math.round(value);
	const text =
		Math.abs(value - rounded) < 1e-9 ? String(rounded) : String(Number(value.toFixed(2)));
	return unit === 'ms' ? `${text} ms` : text;
}

/** Human unit label: the raw unit token, with `1` spelled out. */
export function unitLabel(unit: string): string {
	return unit === '1' ? 'count' : unit;
}

/** Short boot label (first 8 hex chars) for restart identity in tables. */
export function shortBootId(bootId: string): string {
	return bootId === '' ? '—' : bootId.slice(0, 8);
}

export interface ScaledPoint {
	x: number;
	y: number;
}

export interface SeriesPath {
	bootId: string;
	points: ScaledPoint[];
}

/**
 * Scales counter/gauge window points into per-boot polylines inside a
 * `width`×`height` plot (padding included). Lines break at boot changes
 * so a cumulative restart reset is never drawn as a fake continuation.
 * Returns no paths when there is nothing plottable.
 */
export function scaleTimeSeries(
	points: MetricPoint[],
	width: number,
	height: number,
	padding: number
): SeriesPath[] {
	const plottable = points.filter((point) => point.value !== null);
	if (plottable.length === 0) return [];
	const times = plottable.map((point) => point.observedAtMs);
	const values = plottable.map((point) => point.value as number);
	const minTime = Math.min(...times);
	const maxTime = Math.max(...times);
	const minValue = Math.min(...values);
	const maxValue = Math.max(...values);
	const innerWidth = Math.max(1, width - padding * 2);
	const innerHeight = Math.max(1, height - padding * 2);
	const xFor = (time: number) =>
		padding +
		(maxTime === minTime ? innerWidth / 2 : ((time - minTime) / (maxTime - minTime)) * innerWidth);
	const yFor = (value: number) =>
		padding +
		innerHeight -
		(maxValue === minValue
			? innerHeight / 2
			: ((value - minValue) / (maxValue - minValue)) * innerHeight);
	const paths: SeriesPath[] = [];
	for (const point of plottable) {
		const scaled = { x: xFor(point.observedAtMs), y: yFor(point.value as number) };
		const last = paths[paths.length - 1];
		if (last && last.bootId === point.bootId) last.points.push(scaled);
		else paths.push({ bootId: point.bootId, points: [scaled] });
	}
	return paths;
}

/** SVG path `d` for one scaled polyline (single points become a dot segment). */
export function pathFromPoints(points: ScaledPoint[]): string {
	if (points.length === 0) return '';
	if (points.length === 1) {
		const { x, y } = points[0];
		return `M ${x} ${y} L ${x + 0.01} ${y}`;
	}
	return points.map((point, index) => `${index === 0 ? 'M' : 'L'} ${point.x} ${point.y}`).join(' ');
}

export interface HistogramBar {
	/** Bucket upper-bound label (`5`, `10`, …, `+Inf`). */
	label: string;
	count: number;
	heightRatio: number;
}

/**
 * Scales summed window bucket counts into bars. `bounds` are the explicit
 * finite millisecond bounds; the trailing count is the `+Inf` bucket.
 */
export function histogramBars(bounds: number[], counts: number[]): HistogramBar[] {
	if (counts.length === 0) return [];
	const maxCount = Math.max(...counts, 0);
	return counts.map((count, index) => ({
		label: index < bounds.length ? formatMetricValue(bounds[index], 'ms') : '+Inf',
		count,
		heightRatio: maxCount === 0 ? 0 : count / maxCount
	}));
}
