<script lang="ts">
	import {
		METRICS_RANGE_OPTIONS,
		formatMetricValue,
		formatMetricsDayTime,
		formatMetricsTime,
		histogramBars,
		pathFromPoints,
		scaleTimeSeries,
		shortBootId,
		unitLabel,
		type MetricPoint,
		type MetricSeries,
		type MetricsRange
	} from '#lib/metrics/client.js';
	import type { MetricsController } from '#lib/metrics/controller.svelte.js';
	import type { LogViewEntry } from '#lib/logs/controller.svelte.js';
	import { DiagnosticsController } from '#lib/diagnostics/controller.svelte.js';
	import TracesPanel from '#lib/components/metrics/TracesPanel.svelte';
	import ErrorsPanel from '#lib/components/metrics/ErrorsPanel.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import { ArrowLeft, RefreshCw } from '@lucide/svelte';

	interface Props {
		controller: MetricsController;
		/** Traces/errors state; a fresh one is created when the host does not supply it. */
		diagnostics?: DiagnosticsController;
		/** Current log-view entries for trace-linked records (exact trace id match). */
		logEntries?: LogViewEntry[];
		/**
		 * Hosted inside the diagnostics dock: the dock supplies the title
		 * and the Traces/Errors tabs, so the page header's back/title
		 * block and this view's own tab list are hidden and only the
		 * metrics section (range + refresh + content) renders.
		 */
		embedded?: boolean;
		onBack: () => void;
	}

	let {
		controller,
		diagnostics = new DiagnosticsController(),
		logEntries,
		embedded = false,
		onBack
	}: Props = $props();

	/** Active diagnostics tab. Metrics stays the default landing tab. */
	let tab = $state('metrics');

	const KIND_SECTIONS = [
		{ kind: 'counter', title: 'Counters' },
		{ kind: 'gauge', title: 'Gauges' },
		{ kind: 'histogram', title: 'Histograms' }
	] as const;

	const payload = $derived(controller.payload);
	const disabled = $derived(controller.status === 'disabled');
	const busy = $derived(controller.status === 'loading' || controller.refreshing);
	const refreshDisabled = $derived(
		tab === 'traces'
			? diagnostics.tracesStatus === 'disabled'
			: tab === 'errors'
				? diagnostics.errorsStatus === 'disabled'
				: disabled || controller.refreshing
	);

	/** Tab switches lazily load their section; the metrics tab is loaded by the host on open. */
	function handleTabChange(value: string): void {
		tab = value;
		if (value === 'traces') void diagnostics.refreshTraces();
		else if (value === 'errors') void diagnostics.refreshErrors();
	}

	/** Refresh reloads whichever section is showing. */
	async function handleRefresh(): Promise<void> {
		if (tab === 'traces') await diagnostics.refreshTraces();
		else if (tab === 'errors') await diagnostics.refreshErrors();
		else await controller.refresh();
	}

	/** Correlated jump from an error row to its trace detail. */
	function openTraceFromError(traceId: string): void {
		tab = 'traces';
		void diagnostics.refreshTraces();
		void diagnostics.openTrace(traceId);
	}

	function attrsText(series: MetricSeries): string {
		const entries = Object.entries(series.attrs);
		return entries.length === 0 ? '' : entries.map(([k, v]) => `${k}=${v}`).join(' ');
	}

	function temporalityText(series: MetricSeries): string {
		if (series.kind === 'counter') return 'cumulative since boot';
		if (series.kind === 'histogram') return 'delta per flush window';
		return 'last value';
	}

	function latestText(series: MetricSeries): string {
		const point = series.latest;
		if (point === null) return 'No data recorded';
		if (series.kind === 'histogram') {
			const average =
				point.count !== null && point.count > 0 && point.sum !== null
					? formatMetricValue(point.sum / point.count, 'ms')
					: '—';
			return `avg ${average} at ${formatMetricsDayTime(point.observedAtMs)}`;
		}
		return `${formatMetricValue(point.value, series.unit)} at ${formatMetricsDayTime(point.observedAtMs)}`;
	}

	function inRangeText(series: MetricSeries): string {
		if (series.window.pointCount === 0) return 'No data';
		if (series.kind === 'counter') {
			return `+${formatMetricValue(series.window.delta, series.unit)}`;
		}
		if (series.kind === 'histogram') {
			return `${series.window.count ?? 0} measured · avg ${formatMetricValue(series.window.averageMs, 'ms')}`;
		}
		const last = series.points[series.points.length - 1];
		return last ? formatMetricValue(last.value, series.unit) : 'No data';
	}

	function bootNote(point: MetricPoint): string {
		const current = payload?.bootId ?? '';
		return current !== '' && point.bootId !== '' && point.bootId !== current
			? 'previous run'
			: 'this run';
	}

	function sumBuckets(series: MetricSeries): { bounds: number[]; counts: number[] } {
		if (series.window.bucketBounds && series.window.bucketCounts) {
			return { bounds: series.window.bucketBounds, counts: series.window.bucketCounts };
		}
		const bounds = payload?.limits.histogramBoundsMs ?? [];
		const counts = new Array<number>(bounds.length + 1).fill(0);
		for (const point of series.points) {
			if (point.bucketCounts) {
				point.bucketCounts.forEach((count, index) => {
					counts[index] = (counts[index] ?? 0) + count;
				});
			}
		}
		return { bounds, counts };
	}

	function valueExtent(series: MetricSeries): { min: number; max: number } | null {
		const values = series.points
			.map((point) => point.value)
			.filter((value): value is number => value !== null);
		if (values.length === 0) return null;
		return { min: Math.min(...values), max: Math.max(...values) };
	}

	async function handleRange(value: string): Promise<void> {
		const option = METRICS_RANGE_OPTIONS.find((entry) => entry.value === value);
		if (!option) return;
		await controller.setRange(option.value as MetricsRange);
	}
</script>

<section
	id="diagnostics-view"
	data-vael-part="diagnostics"
	aria-label="Diagnostics"
	class="flex min-h-0 flex-1 flex-col bg-background"
>
	<div class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 px-3 pt-3 pb-2">
		{#if !embedded}
			<Button variant="ghost" size="sm" class="h-11 min-h-11 px-3" onclick={onBack}>
				<ArrowLeft />
				Back
			</Button>
			<div class="min-w-0">
				<h2 class="text-sm font-semibold">Diagnostics</h2>
				<p class="text-xs text-muted-foreground">
					Local sample metrics, traces, and errors recorded by this server. Not exported to
					OpenTelemetry.
				</p>
			</div>
		{/if}
		<div class="ml-auto flex flex-wrap items-center gap-x-3 gap-y-2">
			{#if tab === 'metrics'}
				<span class="flex items-center gap-2">
					<Label for="metrics-range" class="text-xs text-muted-foreground">Range</Label>
					<Select.Root
						type="single"
						bind:value={controller.range}
						disabled={disabled || busy}
						onValueChange={(value: string) => void handleRange(value)}
					>
						<Select.Trigger
							id="metrics-range"
							size="sm"
							class="h-11 min-h-11 w-44"
							aria-label="Metrics range"
						>
							{METRICS_RANGE_OPTIONS.find((o) => o.value === controller.range)?.label}
						</Select.Trigger>
						<Select.Content>
							{#each METRICS_RANGE_OPTIONS as option (option.value)}
								<Select.Item value={option.value} label={option.label} class="min-h-11">
									{option.label}
								</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
				</span>
			{/if}
			<Button
				size="sm"
				class="h-11 min-h-11 px-3"
				disabled={refreshDisabled}
				onclick={() => void handleRefresh()}
			>
				<RefreshCw />
				Refresh
			</Button>
		</div>
	</div>

	<Tabs.Root
		bind:value={tab}
		onValueChange={(value: string) => handleTabChange(value)}
		class="flex min-h-0 flex-1 flex-col"
	>
		{#if !embedded}
			<div class="shrink-0 px-3 pb-2">
				<Tabs.List aria-label="Diagnostics sections" class="h-11 min-h-11 w-full max-w-md">
					<Tabs.Trigger value="metrics" class="min-h-11">Metrics</Tabs.Trigger>
					<Tabs.Trigger value="traces" class="min-h-11">Traces</Tabs.Trigger>
					<Tabs.Trigger value="errors" class="min-h-11">Errors</Tabs.Trigger>
				</Tabs.List>
			</div>
		{/if}

		<Tabs.Content value="metrics" class="min-h-0 flex-1 overflow-y-auto px-3 pb-4">
			{#if controller.errorMessage !== null && !disabled}
				<div
					role="alert"
					class="mb-2 bg-[var(--vael-status-danger-tint)] px-2 py-1.5 text-xs text-[var(--vael-status-danger)]"
				>
					{controller.errorMessage}
				</div>
			{/if}
			{#if payload !== null}
				<p class="pb-2 text-xs text-muted-foreground" aria-live="polite">
					Last refreshed {formatMetricsTime(payload.generatedAtMs)} · {payload.meta.seriesCount}
					series · {payload.meta.pointsReturned} points
					{#if payload.meta.droppedMeasurements > 0}
						· {payload.meta.droppedMeasurements} dropped this run
					{/if}
					{#if payload.meta.truncated}
						· showing the first {payload.limits.maxPointsReturned} points
					{/if}
				</p>
			{/if}

			{#if disabled}
				<div class="space-y-1 py-2 text-sm text-muted-foreground">
					<p>{controller.errorMessage ?? 'Metrics are not enabled on this server.'}</p>
					<p>
						Restart the server with VAELSTAN_OBS_ENABLED=1 and VAELSTAN_OBS_METRICS_ENABLED=1, and
						set VAELSTAN_OBS_METRICS_DB to a database file path.
					</p>
				</div>
			{:else if payload === null}
				<p class="py-2 text-sm text-muted-foreground">
					{controller.status === 'error' ? 'Metrics could not be loaded.' : 'Loading metrics…'}
				</p>
			{:else if payload.series.length === 0}
				<p class="py-2 text-sm text-muted-foreground">
					No metrics recorded yet. Measurements appear here after chat turns run and are flushed to
					the local database.
				</p>
			{:else}
				<Table.Root aria-label="Metrics summary">
					<Table.Header>
						<Table.Row>
							<Table.Head scope="col">Metric</Table.Head>
							<Table.Head scope="col">Attributes</Table.Head>
							<Table.Head scope="col">Unit</Table.Head>
							<Table.Head scope="col" class="text-right">Latest</Table.Head>
							<Table.Head scope="col" class="text-right">In this range</Table.Head>
						</Table.Row>
					</Table.Header>
					<Table.Body>
						{#each payload.series as series, index (index)}
							<Table.Row>
								<Table.Cell class="font-medium [overflow-wrap:anywhere] whitespace-normal">
									{series.instrument}
								</Table.Cell>
								<Table.Cell class="[overflow-wrap:anywhere] whitespace-normal">
									{attrsText(series) === '' ? 'No attributes' : attrsText(series)}
								</Table.Cell>
								<Table.Cell>{unitLabel(series.unit)}</Table.Cell>
								<Table.Cell class="text-right whitespace-normal tabular-nums">
									{latestText(series)}
								</Table.Cell>
								<Table.Cell class="text-right whitespace-normal tabular-nums">
									{inRangeText(series)}
								</Table.Cell>
							</Table.Row>
						{/each}
					</Table.Body>
				</Table.Root>

				{#each KIND_SECTIONS as section, sectionIndex (section.kind)}
					{@const kindSeries = payload.series.filter((s) => s.kind === section.kind)}
					{#if kindSeries.length > 0}
						{#if sectionIndex > 0}<Separator class="my-4" />{/if}
						<h3 class="pt-2 text-sm font-semibold">
							{section.title}
							<span class="font-normal text-muted-foreground">({kindSeries.length})</span>
						</h3>
						{#each kindSeries as series, seriesIndex (seriesIndex)}
							{@const headingId = `metrics-${section.kind}-${seriesIndex}`}
							{@const extent = valueExtent(series)}
							{@const paths =
								series.kind === 'histogram' ? [] : scaleTimeSeries(series.points, 640, 180, 28)}
							{@const buckets = series.kind === 'histogram' ? sumBuckets(series) : null}
							{@const bars = buckets ? histogramBars(buckets.bounds, buckets.counts) : []}
							<section aria-labelledby={headingId} class="pt-3">
								<h4 id={headingId} class="text-sm font-medium">
									{series.instrument}
									{#if attrsText(series) !== ''}
										<span class="font-mono text-xs font-normal text-muted-foreground">
											{attrsText(series)}
										</span>
									{/if}
								</h4>
								<p class="text-xs text-muted-foreground">
									{series.kind} · {unitLabel(series.unit)} ({series.unit}) · {temporalityText(
										series
									)} · latest: {latestText(series)}
									{#if series.latest !== null}
										· boot {shortBootId(series.latest.bootId)} ({bootNote(series.latest)})
									{/if}
								</p>

								{#if series.points.length === 0}
									<p class="py-1 text-sm text-muted-foreground">No data in this range.</p>
								{:else if series.kind === 'histogram'}
									<p class="py-1 text-xs text-muted-foreground">
										{series.window.count ?? 0} measured · sum {formatMetricValue(
											series.window.sum,
											'ms'
										)} · average {formatMetricValue(series.window.averageMs, 'ms')}
									</p>
									<svg
										aria-hidden="true"
										viewBox="0 0 640 180"
										preserveAspectRatio="none"
										class="mt-1 h-44 w-full"
									>
										{#each bars as bar, barIndex (barIndex)}
											{@const barWidth = 560 / Math.max(1, bars.length)}
											{@const barHeight = Math.max(0, bar.heightRatio * 120)}
											<rect
												x={40 + barIndex * barWidth + 2}
												y={140 - barHeight}
												width={Math.max(1, barWidth - 4)}
												height={barHeight}
												fill="var(--vael-chart-3)"
											>
												<title>{bar.label}: {bar.count}</title>
											</rect>
											<text
												x={40 + barIndex * barWidth + barWidth / 2}
												y={158}
												text-anchor="middle"
												font-size="10"
												fill="var(--vael-text-muted)"
											>
												{bar.label}
											</text>
										{/each}
									</svg>
									<Table.Root aria-label={`${series.instrument} bucket counts`}>
										<Table.Header>
											<Table.Row>
												<Table.Head scope="col">Bucket up to</Table.Head>
												<Table.Head scope="col" class="text-right">Count</Table.Head>
											</Table.Row>
										</Table.Header>
										<Table.Body>
											{#each bars as bar, barIndex (barIndex)}
												<Table.Row>
													<Table.Cell>{bar.label}</Table.Cell>
													<Table.Cell class="text-right tabular-nums">{bar.count}</Table.Cell>
												</Table.Row>
											{/each}
										</Table.Body>
									</Table.Root>
								{:else}
									<svg
										aria-hidden="true"
										viewBox="0 0 640 180"
										preserveAspectRatio="none"
										class="mt-1 h-44 w-full"
									>
										<line
											x1="28"
											y1="152"
											x2="612"
											y2="152"
											stroke="var(--vael-border-default)"
											stroke-width="1"
										/>
										{#each paths as path, pathIndex (pathIndex)}
											<path
												d={pathFromPoints(path.points)}
												fill="none"
												stroke={series.kind === 'counter'
													? 'var(--vael-chart-1)'
													: 'var(--vael-chart-2)'}
												stroke-width="2"
											/>
											{#each path.points as scaledPoint, pointIndex (pointIndex)}
												<circle
													cx={scaledPoint.x}
													cy={scaledPoint.y}
													r="2.5"
													fill={series.kind === 'counter'
														? 'var(--vael-chart-1)'
														: 'var(--vael-chart-2)'}
												/>
											{/each}
										{/each}
										{#if extent !== null}
											<text
												x="612"
												y="24"
												text-anchor="end"
												font-size="11"
												fill="var(--vael-text-muted)"
											>
												{formatMetricValue(extent.max, series.unit)}
											</text>
											{#if extent.min < extent.max}
												<text
													x="612"
													y="168"
													text-anchor="end"
													font-size="11"
													fill="var(--vael-text-muted)"
												>
													{formatMetricValue(extent.min, series.unit)}
												</text>
											{/if}
										{/if}
									</svg>
									<p class="text-xs text-muted-foreground">
										{formatMetricsDayTime(series.points[0].observedAtMs)} – {formatMetricsDayTime(
											series.points[series.points.length - 1].observedAtMs
										)}
										{#if paths.length > 1}
											· the line breaks at each restart
										{/if}
									</p>
									<Table.Root aria-label={`${series.instrument} values`}>
										<Table.Header>
											<Table.Row>
												<Table.Head scope="col">Time</Table.Head>
												<Table.Head scope="col">Boot</Table.Head>
												<Table.Head scope="col" class="text-right">
													{series.kind === 'counter'
														? `Cumulative (${unitLabel(series.unit)})`
														: `Value (${unitLabel(series.unit)})`}
												</Table.Head>
											</Table.Row>
										</Table.Header>
										<Table.Body>
											{#each series.points as point, pointIndex (pointIndex)}
												<Table.Row>
													<Table.Cell class="whitespace-normal tabular-nums">
														{formatMetricsDayTime(point.observedAtMs)}
													</Table.Cell>
													<Table.Cell class="font-mono text-xs whitespace-normal">
														{shortBootId(point.bootId)} ({bootNote(point)})
													</Table.Cell>
													<Table.Cell class="text-right tabular-nums">
														{formatMetricValue(point.value, series.unit)}
													</Table.Cell>
												</Table.Row>
											{/each}
										</Table.Body>
									</Table.Root>
								{/if}
							</section>
						{/each}
					{/if}
				{/each}
			{/if}
		</Tabs.Content>

		<Tabs.Content value="traces" class="min-h-0 flex-1 overflow-y-auto px-3 pb-4">
			<TracesPanel controller={diagnostics} {logEntries} />
		</Tabs.Content>

		<Tabs.Content value="errors" class="min-h-0 flex-1 overflow-y-auto px-3 pb-4">
			<ErrorsPanel controller={diagnostics} onOpenTrace={openTraceFromError} />
		</Tabs.Content>
	</Tabs.Root>
</section>
