<script lang="ts">
	import ComponentPageHeader from './ComponentPageHeader.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Search } from '@lucide/svelte';

	interface CatalogueEntry {
		name: string;
		description: string;
		/** Live route, or null while the entry is only planned. */
		href: string | null;
		keywords: string;
	}

	const CATALOGUE: CatalogueEntry[] = [
		{
			name: 'Forms',
			description: 'Notebook entry form with labels, select, radios, switch, and preview.',
			href: '/components/forms',
			keywords: 'form input select radio switch textarea'
		},
		{
			name: 'Lists & dialogs',
			description: 'Searchable table, entry sheet, and destructive-confirmation dialogs.',
			href: '/components/lists',
			keywords: 'table list dialog sheet confirm delete'
		},
		{
			name: 'AI elements',
			description: 'Local-only AI elements demo answering from the bundled sample files.',
			href: '/components/ai',
			keywords: 'ai chat answer conversation'
		},
		{
			name: 'Inputs',
			description:
				'Checkbox (incl. mixed state), combobox, slider, toggle group, calendar and range pickers, and a code input.',
			href: '/components/inputs',
			keywords: 'checkbox combobox slider toggle calendar date range otp code'
		},
		{
			name: 'Validation',
			description: 'Blur and submit validation with a linked error summary and focus management.',
			href: '/components/validation',
			keywords: 'validation errors form submit focus aria'
		},
		{
			name: 'Feedback',
			description:
				'Alerts, badges, tooltips, popovers, progress, spinner, skeleton, and toasts with undo.',
			href: '/components/feedback',
			keywords: 'alert badge tooltip popover progress spinner skeleton toast undo'
		},
		{
			name: 'Navigation',
			description:
				'Animated tabs, accordion, collapsible, breadcrumb, pagination, context menu, and hover card.',
			href: '/components/navigation',
			keywords: 'tabs animated accordion collapsible breadcrumb pagination context menu hover'
		},
		{
			name: 'Charts',
			description:
				'Interactive line, bar, and donut charts over the bundled files, with filter and a data table.',
			href: '/components/charts',
			keywords: 'chart line bar donut graph data table filter'
		},
		{
			name: 'Calendar',
			description:
				'Day, week, two-week, month, and agenda views over synthetic local events — add, edit, and delete stay on the page.',
			href: '/components/calendar',
			keywords: 'calendar month week agenda events day two weeks schedule'
		},
		{
			name: 'Data grid',
			description:
				'Virtual scrolling or paged browsing over 10,000 sample work records, with sorting, filtering, selection, and column controls.',
			href: '/components/data-grid',
			keywords: 'data grid table virtual scroll paging sorting filter selection records'
		},
		{
			name: 'Sign-in demo',
			description:
				'Labelled local fictional demo: choose an invented account on this page only — no real authentication.',
			href: '/sign-in',
			keywords: 'sign in login demo fictional account'
		},
		{
			name: 'AI File Tree',
			description:
				'The shared workspace file tree in the AI elements page — preview a bundled file or insert its path into your question.',
			href: '/components/ai',
			keywords: 'ai file tree explorer folders bundled files preview insert'
		}
	];

	let query = $state('');
	const filtered = $derived(
		CATALOGUE.filter((entry) => {
			const needle = query.trim().toLowerCase();
			if (needle === '') return true;
			return `${entry.name} ${entry.description} ${entry.keywords}`.toLowerCase().includes(needle);
		})
	);
</script>

<div data-vael-part="component-index" class="min-h-0 flex-1 overflow-y-auto px-4 py-6">
	<div class="mx-auto w-full max-w-5xl space-y-8">
		<ComponentPageHeader
			title="Components"
			description="Searchable index of the working control demos in this sample. Every linked page runs real controls over the bundled sample files."
		/>

		<section aria-labelledby="components-search-heading" class="max-w-md space-y-2">
			<h2 id="components-search-heading" class="sr-only">Search components</h2>
			<div class="relative">
				<Search
					class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
					aria-hidden="true"
				/>
				<Input
					id="components-search"
					type="search"
					bind:value={query}
					placeholder="Search components…"
					aria-label="Search components"
					class="h-11 min-h-11 pl-8"
					autocomplete="off"
				/>
			</div>
			<p class="text-sm text-muted-foreground" aria-live="polite">
				{filtered.length} of {CATALOGUE.length} entries
			</p>
		</section>

		{#if filtered.length === 0}
			<p class="py-8 text-center text-sm text-muted-foreground">
				No components match “{query.trim()}”.
			</p>
		{:else}
			<ul class="grid grid-cols-1 gap-3 sm:grid-cols-2" aria-label="Component demos">
				{#each filtered as entry (entry.name)}
					<li>
						{#if entry.href !== null}
							<Button
								variant="outline"
								href={entry.href}
								class="h-auto w-full flex-col items-start gap-1 rounded-none px-4 py-3 text-left whitespace-normal"
							>
								<span class="text-sm font-medium">{entry.name}</span>
								<span class="text-sm whitespace-normal text-muted-foreground">
									{entry.description}
								</span>
							</Button>
						{:else}
							<div
								class="hairline flex h-full flex-col gap-1 rounded-none border bg-[var(--vael-bg-sunken)] px-4 py-3"
								aria-label="{entry.name} — planned, not yet available"
							>
								<span class="flex items-center gap-2 text-sm font-medium">
									{entry.name}
									<Badge variant="secondary">Planned</Badge>
								</span>
								<span class="text-sm text-muted-foreground">{entry.description}</span>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	</div>
</div>
