<script lang="ts">
	import {
		ChartContainer,
		ChartTooltip,
		type ChartConfig
	} from '#lib/components/ui/chart/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { projectEntries, splitProjectPath } from '#lib/layouts/projects.js';
	import { BarChart, LineChart, PieChart } from 'layerchart';

	const entries = projectEntries();
	const kinds = [...new Set(entries.map((entry) => entry.kind))];

	// Real sample data: line counts of the bundled workspace files.
	const chartConfig: ChartConfig = {
		lines: { label: 'Lines', color: 'var(--color-chart-1)' },
		characters: { label: 'Characters', color: 'var(--color-chart-2)' }
	};

	let kindFilter = $state('all');
	let showTable = $state(false);

	const filtered = $derived(
		kindFilter === 'all' ? entries : entries.filter((entry) => entry.kind === kindFilter)
	);
	const barData = $derived(
		filtered.map((entry) => ({
			file: splitProjectPath(entry.path).title,
			path: entry.path,
			lines: entry.lines,
			characters: entry.characters
		}))
	);
	const lineData = $derived([...barData].sort((a, b) => a.path.localeCompare(b.path)));

	// Donut + legend derive from the SAME filtered dataset as the bar,
	// line, and table, so every view agrees after filtering.
	const kindTotals = $derived(
		kinds
			.map((kind) => ({
				kind,
				lines: filtered
					.filter((entry) => entry.kind === kind)
					.reduce((sum, entry) => sum + entry.lines, 0)
			}))
			.filter((row) => row.lines > 0)
	);
	const KIND_COLORS = [
		'var(--color-chart-1)',
		'var(--color-chart-2)',
		'var(--color-chart-3)',
		'var(--color-chart-4)',
		'var(--color-chart-5)'
	];
	// Stable kind-to-color mapping shared by the donut arcs and the
	// legend swatches, independent of the current filter.
	function kindColor(kind: string): string {
		return KIND_COLORS[Math.max(0, kinds.indexOf(kind)) % KIND_COLORS.length];
	}
</script>

{#snippet chartTooltip()}
	<ChartTooltip />
{/snippet}

<section aria-labelledby="charts-heading" class="charts-plot space-y-8">
	<div>
		<h2 id="charts-heading" class="text-lg font-semibold">Charts</h2>
		<p class="mt-1 max-w-2xl text-sm text-muted-foreground">
			Line, bar, and donut views over the bundled sample files. Filter by file kind, hover for
			values, or open the data table for the same numbers as text.
		</p>
	</div>

	<section aria-labelledby="charts-filter-heading" class="space-y-3">
		<h3 id="charts-filter-heading" class="font-medium">Filter by kind</h3>
		<div class="flex flex-wrap items-center gap-3">
			<ToggleGroup.Root
				type="single"
				bind:value={kindFilter}
				aria-label="Filter files by kind"
				class="flex-wrap justify-start"
			>
				<ToggleGroup.Item value="all" class="min-h-11 px-3">All kinds</ToggleGroup.Item>
				{#each kinds as kind (kind)}
					<ToggleGroup.Item value={kind} class="min-h-11 px-3">{kind}</ToggleGroup.Item>
				{/each}
			</ToggleGroup.Root>
			<Button
				variant={showTable ? 'secondary' : 'outline'}
				class="min-h-11"
				aria-pressed={showTable}
				onclick={() => (showTable = !showTable)}
			>
				Data table
			</Button>
		</div>
		<p class="text-sm text-muted-foreground" aria-live="polite">
			Showing {filtered.length} of {entries.length} files
			{kindFilter === 'all' ? '' : `of kind ${kindFilter}`}.
		</p>
	</section>

	{#if showTable}
		<section aria-labelledby="charts-table-heading" class="space-y-3">
			<h3 id="charts-table-heading" class="font-medium">Sample files as data</h3>
			<Table.Root>
				<Table.Header>
					<Table.Row>
						<Table.Head>File</Table.Head>
						<Table.Head>Kind</Table.Head>
						<Table.Head class="text-right">Lines</Table.Head>
						<Table.Head class="text-right">Characters</Table.Head>
					</Table.Row>
				</Table.Header>
				<Table.Body>
					{#each filtered as entry (entry.id)}
						<Table.Row>
							<Table.Cell class="font-mono text-[13px]">{entry.path}</Table.Cell>
							<Table.Cell>{entry.kind}</Table.Cell>
							<Table.Cell class="text-right font-mono">{entry.lines}</Table.Cell>
							<Table.Cell class="text-right font-mono">{entry.characters}</Table.Cell>
						</Table.Row>
					{/each}
				</Table.Body>
			</Table.Root>
		</section>
	{/if}

	{#if filtered.length === 0}
		<p role="status" class="text-sm text-muted-foreground">
			No sample files match this filter, so there is no chart data to show.
		</p>
	{:else}
		<section aria-labelledby="charts-bar-heading" class="space-y-3">
			<h3 id="charts-bar-heading" class="font-medium">Lines per file</h3>
			<ChartContainer config={chartConfig} class="h-64 w-full max-w-2xl">
				<BarChart
					data={barData}
					padding={{ left: 44, bottom: 84 }}
					x="file"
					series={[{ key: 'lines', label: 'Lines', color: 'var(--color-chart-1)' }]}
					grid
					tooltip={chartTooltip}
				/>
			</ChartContainer>
		</section>

		<section aria-labelledby="charts-line-heading" class="space-y-3">
			<h3 id="charts-line-heading" class="font-medium">Characters per file</h3>
			<ChartContainer config={chartConfig} class="h-64 w-full max-w-2xl">
				<LineChart
					data={lineData}
					padding={{ left: 44, bottom: 84 }}
					x="file"
					series={[{ key: 'characters', label: 'Characters', color: 'var(--color-chart-2)' }]}
					grid
					tooltip={chartTooltip}
				/>
			</ChartContainer>
		</section>

		<section aria-labelledby="charts-pie-heading" class="space-y-3">
			<h3 id="charts-pie-heading" class="font-medium">Line share by kind</h3>
			<ChartContainer config={chartConfig} class="h-64 w-full max-w-md">
				<PieChart
					data={kindTotals}
					key="kind"
					value="lines"
					innerRadius={0.55}
					c={(d: { kind: string }) => kindColor(d.kind)}
					series={[{ key: 'lines', label: 'Lines by kind' }]}
					tooltip={chartTooltip}
				/>
			</ChartContainer>
			<ul
				class="flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground"
				aria-label="Kind totals"
			>
				{#each kindTotals as row (row.kind)}
					<li class="flex items-center gap-1.5">
						<span
							class="inline-block size-2.5 rounded-none"
							style="background:{kindColor(row.kind)}"
							aria-hidden="true"
						></span>
						{row.kind}: {row.lines} lines
					</li>
				{/each}
			</ul>
		</section>
	{/if}
</section>

<style>
	/*
	 * Category labels are angled at every width: long file names
	 * (workspace.json / workspace.yaml) collide horizontally even on
	 * desktop bands. Rotation around the tick keeps each label inside
	 * its band slot; the charts reserve bottom padding below.
	 */
	:global(.charts-plot .lc-axis.placement-bottom .lc-axis-tick-label) {
		transform-box: fill-box;
		transform-origin: top right;
		text-anchor: end;
		translate: 0 6px;
		rotate: -48deg;
	}
	/* At phone widths even angled labels exceed their band slot
	   horizontally, so steepen them and shrink tick text. */
	@media (max-width: 560px) {
		:global(.charts-plot .lc-axis.placement-bottom .lc-axis-tick-label) {
			rotate: -76deg;
			font-size: 8px;
		}
	}
</style>
