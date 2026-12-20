<script lang="ts">
	import HeaderArt from '#lib/components/layouts/HeaderArt.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { splitProjectPath, type ProjectEntry } from '#lib/layouts/projects.js';
	import { LayoutGrid, List, Search } from '@lucide/svelte';

	interface Props {
		/** Real bundled sample entries (see lib/layouts/projects). */
		entries: ProjectEntry[];
		/** Open one entry in the workspace editor. */
		onOpen: (entry: ProjectEntry) => void;
	}

	let { entries, onOpen }: Props = $props();

	let query = $state('');
	let viewMode = $state<'grid' | 'list'>('grid');

	const filtered = $derived(
		entries.filter((entry) => {
			const needle = query.trim().toLowerCase();
			if (needle === '') return true;
			return entry.path.toLowerCase().includes(needle);
		})
	);
</script>

<section data-vael-part="layout-section" class="flex min-h-0 flex-1 flex-col">
	<header
		class="hairline-b relative flex items-end gap-4 px-4 pt-4 pb-0 sm:px-6"
		data-vael-part="section-header"
	>
		<div class="min-w-0 pb-3">
			<h2 class="text-lg font-semibold tracking-tight">Projects</h2>
			<p class="mt-0.5 text-sm text-muted-foreground">
				Bundled sample files. Open one to edit it in the workspace.
			</p>
		</div>
		<!-- Editorial ink illustration at the right end of the title rule:
		     reserved space, bottom merged into the divider, no box. -->
		<HeaderArt art="airship" class="mb-0 ml-auto hidden h-24 w-56 sm:block lg:w-72" />
	</header>

	<div class="hairline-b flex flex-wrap items-center gap-2 px-4 py-3 sm:px-6">
		<div class="relative min-w-0 flex-1 sm:max-w-xs">
			<Search
				class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
				aria-hidden="true"
			/>
			<Input
				id="projects-search"
				type="search"
				bind:value={query}
				placeholder="Search files"
				aria-label="Search sample files"
				class="h-9 min-h-9 pl-8"
				autocomplete="off"
			/>
		</div>
		<div class="ml-auto flex items-center gap-1" role="group" aria-label="View mode">
			<Button
				variant="ghost"
				size="icon-sm"
				class="min-h-11 min-w-11"
				aria-label="Grid view"
				aria-pressed={viewMode === 'grid'}
				onclick={() => (viewMode = 'grid')}
			>
				<LayoutGrid />
			</Button>
			<Button
				variant="ghost"
				size="icon-sm"
				class="min-h-11 min-w-11"
				aria-label="List view"
				aria-pressed={viewMode === 'list'}
				onclick={() => (viewMode = 'list')}
			>
				<List />
			</Button>
		</div>
	</div>

	<div class="min-h-0 flex-1 overflow-y-auto px-4 py-4 sm:px-6">
		{#if filtered.length === 0}
			<p class="py-8 text-center text-sm text-muted-foreground">
				No sample files match “{query.trim()}”.
			</p>
		{:else if viewMode === 'grid'}
			<ul aria-label="Sample files" class="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
				{#each filtered as entry (entry.id)}
					{@const parts = splitProjectPath(entry.path)}
					<li>
						<Button
							variant="outline"
							class="h-auto w-full flex-col items-start gap-1 rounded-none px-3 py-3 text-left whitespace-normal"
							onclick={() => onOpen(entry)}
						>
							<span class="flex w-full items-baseline gap-2">
								<span class="truncate text-sm font-medium">{entry.title}</span>
								<span class="shrink-0 font-mono text-[11px] text-muted-foreground">
									{entry.kind}
								</span>
							</span>
							<span class="w-full truncate font-mono text-xs text-muted-foreground">
								{parts.dir || './'}
							</span>
							<span class="w-full text-xs text-muted-foreground">
								{entry.lines} lines
								{#if entry.dirty}
									· unsaved changes
								{/if}
							</span>
						</Button>
					</li>
				{/each}
			</ul>
		{:else}
			<ul aria-label="Sample files" class="flex flex-col">
				{#each filtered as entry (entry.id)}
					<li class="hairline-b last:border-b-0">
						<Button
							variant="ghost"
							class="h-auto min-h-11 w-full justify-start gap-3 rounded-none px-2 py-2 text-left whitespace-normal"
							onclick={() => onOpen(entry)}
						>
							<span class="min-w-0 flex-1 truncate font-mono text-[13px]">
								<span class="text-muted-foreground">
									{splitProjectPath(entry.path).dir}
								</span>{entry.title}
							</span>
							<span class="shrink-0 text-xs text-muted-foreground">{entry.lines} lines</span>
							{#if entry.dirty}
								<span class="shrink-0 text-xs">Unsaved</span>
							{/if}
						</Button>
					</li>
				{/each}
			</ul>
		{/if}
	</div>
</section>
