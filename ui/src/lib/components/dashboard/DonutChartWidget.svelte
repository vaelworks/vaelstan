<script lang="ts">
	import {
		ChartContainer,
		ChartTooltip,
		type ChartConfig
	} from '#lib/components/ui/chart/index.js';
	import type { ProjectEntry } from '#lib/layouts/projects.js';
	import { PieChart } from 'layerchart';

	interface Props {
		/** Bundled sample entries (real local data, labelled as sample). */
		entries: ProjectEntry[];
	}

	let { entries }: Props = $props();

	const chartConfig: ChartConfig = {
		lines: { label: 'Lines', color: 'var(--color-chart-1)' }
	};

	const kinds = $derived([...new Set(entries.map((entry) => entry.kind))].sort());
	const totals = $derived(
		kinds
			.map((kind) => ({
				kind,
				lines: entries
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
	function kindColor(kind: string): string {
		return KIND_COLORS[Math.max(0, kinds.indexOf(kind)) % KIND_COLORS.length];
	}
</script>

{#snippet chartTooltip()}
	<ChartTooltip />
{/snippet}

<div class="space-y-3">
	<p class="text-xs text-muted-foreground">
		Sample data — share of lines by file kind, reflecting current local edits.
	</p>
	{#if totals.length === 0}
		<p role="status" class="text-sm text-muted-foreground">No sample files to chart.</p>
	{:else}
		<ChartContainer config={chartConfig} class="h-48 w-full max-w-64">
			<PieChart
				data={totals}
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
			aria-label="Lines by kind"
		>
			{#each totals as row (row.kind)}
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
	{/if}
</div>
