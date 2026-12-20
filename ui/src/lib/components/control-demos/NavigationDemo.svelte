<script lang="ts">
	import AnimatedTabs from './animated-tabs.svelte';
	import * as Accordion from '#lib/components/ui/accordion/index.js';
	import * as Breadcrumb from '#lib/components/ui/breadcrumb/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import * as ContextMenu from '#lib/components/ui/context-menu/index.js';
	import * as HoverCard from '#lib/components/ui/hover-card/index.js';
	import * as Pagination from '#lib/components/ui/pagination/index.js';
	import { APP_SHELL_CONTEXT, type AppShellContext } from '#lib/shell-context.js';
	import { projectEntries } from '#lib/layouts/projects.js';
	import { Check, ChevronDown, Copy, FolderOpen } from '@lucide/svelte';
	import { getContext } from 'svelte';

	const shell = getContext<AppShellContext | undefined>(APP_SHELL_CONTEXT);
	const entries = projectEntries();

	// Animated tab examples (indicator motion is gated in animated-tabs.svelte).
	let underlineTab = $state('files');
	let pillTab = $state('day');

	// Pagination over the real bundled entries.
	const PER_PAGE = 3;
	let page = $state(1);
	const totalPages = $derived(Math.ceil(entries.length / PER_PAGE));
	const pageEntries = $derived(entries.slice((page - 1) * PER_PAGE, page * PER_PAGE));

	// Context menu feedback.
	let reviewed = $state(false);
	let contextStatus = $state('');

	async function copyPath(): Promise<void> {
		try {
			await navigator.clipboard.writeText('README.md');
			contextStatus = 'Copied README.md to the clipboard.';
		} catch {
			contextStatus = 'Copying needs clipboard permission in this browser.';
		}
	}

	async function openInWorkspace(): Promise<void> {
		if (!shell) {
			contextStatus = 'Open README.md from the workspace navigator.';
			return;
		}
		await shell.workspace.openFile('README.md');
		shell.goHome();
	}
</script>

<section aria-labelledby="navigation-heading" class="space-y-8">
	<div>
		<h2 id="navigation-heading" class="text-lg font-semibold">Navigation</h2>
		<p class="mt-1 max-w-2xl text-sm text-muted-foreground">
			Animated tabs, accordion, collapsible panels, breadcrumbs, pagination, a context menu, and a
			hover card — all keyboard operable with real sample actions.
		</p>
	</div>

	<section aria-labelledby="navigation-tabs-heading" class="space-y-5">
		<h3 id="navigation-tabs-heading" class="font-medium">Animated tabs</h3>
		<div class="space-y-2">
			<p class="text-sm text-muted-foreground">
				Sliding underline — selected: <span class="font-mono" aria-live="polite">
					{underlineTab}
				</span>
			</p>
			<AnimatedTabs
				items={[
					{ value: 'files', label: 'Files' },
					{ value: 'search', label: 'Search' },
					{ value: 'settings', label: 'Settings' }
				]}
				bind:value={underlineTab}
				variant="underline"
				aria-label="Animated underline tabs example"
			>
				{#snippet children({ value })}
					{#if value === 'files'}
						<p class="text-sm">
							The Files panel lists the {entries.length} bundled sample files used across this app.
						</p>
					{:else if value === 'search'}
						<p class="text-sm">
							Search matches literal text in the current drafts, case-insensitively.
						</p>
					{:else}
						<p class="text-sm">
							Personal settings cover theme, editor palette, density, and motion for this browser
							profile.
						</p>
					{/if}
				{/snippet}
			</AnimatedTabs>
		</div>

		<div class="space-y-2">
			<p class="text-sm text-muted-foreground">
				Moving pill — selected: <span class="font-mono" aria-live="polite">{pillTab}</span>
			</p>
			<AnimatedTabs
				items={[
					{ value: 'day', label: 'Day' },
					{ value: 'week', label: 'Week' },
					{ value: 'month', label: 'Month' }
				]}
				bind:value={pillTab}
				variant="pill"
				aria-label="Animated pill tabs example"
			>
				{#snippet children({ value })}
					<p class="text-sm">
						{#if value === 'day'}
							One day of sample activity, centred on the selected workspace file.
						{:else if value === 'week'}
							Seven days grouped by weekday for the bundled samples.
						{:else}
							A month view over the same local sample data — no live feed is simulated.
						{/if}
					</p>
				{/snippet}
			</AnimatedTabs>
		</div>
		<p class="text-xs text-muted-foreground">
			Indicator and panel motion runs only when Personal settings allow motion and the OS allows it;
			otherwise tabs switch instantly. Arrow keys move between tabs.
		</p>
	</section>

	<section aria-labelledby="navigation-accordion-heading" class="space-y-3">
		<h3 id="navigation-accordion-heading" class="font-medium">Accordion and collapsible</h3>
		<div class="max-w-xl space-y-4">
			<Accordion.Root type="single">
				<Accordion.Item value="search">
					<Accordion.Trigger>How does search work?</Accordion.Trigger>
					<Accordion.Content>
						Search is literal and case-insensitive: characters like *, ? and [ match themselves in
						the current drafts.
					</Accordion.Content>
				</Accordion.Item>
				<Accordion.Item value="saving">
					<Accordion.Trigger>Where do edits go?</Accordion.Trigger>
					<Accordion.Content>
						Saves stay in this browser under the sample workspace. Nothing is uploaded.
					</Accordion.Content>
				</Accordion.Item>
			</Accordion.Root>

			<Collapsible.Root>
				<Collapsible.Trigger
					class="group flex min-h-11 w-full items-center justify-between rounded-none border px-3 text-sm font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
				>
					<span>README.md details</span>
					<ChevronDown class="size-4 transition-transform group-data-[state=open]:rotate-180" />
				</Collapsible.Trigger>
				<Collapsible.Content class="px-3 pt-2 text-sm text-muted-foreground">
					README.md is the bundled sample notebook guide: {#if entries[0]}{entries[0].lines} lines,
						{entries[0].characters} characters.{/if}
				</Collapsible.Content>
			</Collapsible.Root>
		</div>
	</section>

	<section aria-labelledby="navigation-breadcrumb-heading" class="space-y-3">
		<h3 id="navigation-breadcrumb-heading" class="font-medium">Breadcrumb</h3>
		<Breadcrumb.Root>
			<Breadcrumb.List>
				<Breadcrumb.Item>
					<Breadcrumb.Link href="/">Workspace</Breadcrumb.Link>
				</Breadcrumb.Item>
				<Breadcrumb.Separator />
				<Breadcrumb.Item>
					<Breadcrumb.Link href="/layouts/overview">Layouts</Breadcrumb.Link>
				</Breadcrumb.Item>
				<Breadcrumb.Separator />
				<Breadcrumb.Item>
					<Breadcrumb.Page>Navigation demo</Breadcrumb.Page>
				</Breadcrumb.Item>
			</Breadcrumb.List>
		</Breadcrumb.Root>
	</section>

	<section aria-labelledby="navigation-pagination-heading" class="space-y-3">
		<h3 id="navigation-pagination-heading" class="font-medium">Pagination</h3>
		<ul class="max-w-xl space-y-1 font-mono text-sm" aria-label="Sample files, paged">
			{#each pageEntries as entry (entry.id)}
				<li class="hairline-b flex items-baseline justify-between gap-3 py-1.5">
					<span class="truncate">{entry.path}</span>
					<span class="shrink-0 text-xs text-muted-foreground">{entry.lines} lines</span>
				</li>
			{/each}
		</ul>
		<Pagination.Root count={entries.length} perPage={PER_PAGE} bind:page class="mx-0 justify-start">
			{#snippet children({ pages, range })}
				<Pagination.Content>
					<Pagination.Item>
						<Pagination.Previous />
					</Pagination.Item>
					{#each pages as pageItem (pageItem.key)}
						{#if pageItem.type === 'page'}
							<Pagination.Item>
								<Pagination.Link
									page={pageItem}
									isActive={pageItem.type === 'page' && pageItem.value === page}
								>
									{pageItem.value}
								</Pagination.Link>
							</Pagination.Item>
						{:else}
							<Pagination.Item>
								<Pagination.Ellipsis />
							</Pagination.Item>
						{/if}
					{/each}
					<Pagination.Item>
						<Pagination.Next />
					</Pagination.Item>
				</Pagination.Content>
				<span class="sr-only" aria-live="polite">
					Showing {range.start} to {range.end} of {entries.length} files
				</span>
			{/snippet}
		</Pagination.Root>
		<p class="text-sm text-muted-foreground" aria-live="polite">
			Page {page} of {totalPages}
		</p>
	</section>

	<section aria-labelledby="navigation-context-heading" class="space-y-3">
		<h3 id="navigation-context-heading" class="font-medium">Context menu</h3>
		<ContextMenu.Root>
			<ContextMenu.Trigger
				class="hairline flex min-h-24 w-full max-w-xl items-center justify-center rounded-none border-dashed p-4 text-center text-sm text-muted-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
			>
				<span>
					README.md — right-click, long-press, or use the keyboard menu key.
					{#if reviewed}<span class="font-medium text-foreground"> Marked reviewed.</span>{/if}
				</span>
			</ContextMenu.Trigger>
			<ContextMenu.Content>
				<ContextMenu.Item onSelect={() => void openInWorkspace()}>
					<FolderOpen /> Open in workspace
				</ContextMenu.Item>
				<ContextMenu.Item onSelect={() => void copyPath()}>
					<Copy /> Copy path
				</ContextMenu.Item>
				<ContextMenu.Item onSelect={() => (reviewed = true)}>
					<Check /> Mark reviewed
				</ContextMenu.Item>
			</ContextMenu.Content>
		</ContextMenu.Root>
		<p class="text-sm text-muted-foreground" aria-live="polite">{contextStatus}</p>
	</section>

	<section aria-labelledby="navigation-hover-heading" class="space-y-3">
		<h3 id="navigation-hover-heading" class="font-medium">Hover card</h3>
		<HoverCard.Root>
			<HoverCard.Trigger>
				{#snippet child({ props })}
					<Button {...props} variant="outline" class="min-h-11">Local profile</Button>
				{/snippet}
			</HoverCard.Trigger>
			<HoverCard.Content class="w-72">
				<p class="text-sm font-medium">Local user</p>
				<p class="mt-1 text-sm text-muted-foreground">
					A browser-local sample profile. No sign-in, nothing leaves this browser; portrait and
					settings live in the account menu.
				</p>
			</HoverCard.Content>
		</HoverCard.Root>
	</section>
</section>
