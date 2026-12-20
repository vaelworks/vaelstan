<script lang="ts">
	import HeaderArt from '#lib/components/layouts/HeaderArt.svelte';
	import FileTypeIcon from '#lib/components/workspace/FileTypeIcon.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import * as Resizable from '#lib/components/ui/resizable/index.js';
	import type { ProjectEntry } from '#lib/layouts/projects.js';
	import {
		buildWorkspaceTree,
		findDirectory,
		listDirectories,
		parentDirectory,
		type WorkspaceTreeFolder
	} from '#lib/workspace/tree.js';
	import { X } from '@lucide/svelte';
	import { onMount } from 'svelte';

	interface Props {
		/** Real bundled sample entries (see lib/layouts/projects). */
		entries: ProjectEntry[];
		/** Canonical path of the file open in the Editor, if any. */
		activePath?: string | null;
		/**
		 * Open a file in the Editor. When supplied (the route wires the
		 * shell workspace controller plus navigation to `/`), file
		 * rows call it; otherwise Open renders a plain link to `/`.
		 * Opening never discards a draft: the controller keeps a
		 * separate draft per file.
		 */
		onOpenFile?: (path: string) => void;
	}

	let { entries, activePath = null, onOpenFile }: Props = $props();

	const tree = $derived(
		buildWorkspaceTree(entries.map((entry) => ({ path: entry.path, dirty: entry.dirty })))
	);
	const directories = $derived(listDirectories(tree));
	const entryByPath = $derived(new Map(entries.map((entry) => [entry.path, entry])));

	// The directory containing the Editor's active file starts
	// selected, so the explorer opens where the user already is.
	// svelte-ignore state_referenced_locally
	let selectedDir = $state(activePath !== null ? parentDirectory(activePath) : '');
	let selectedFileId = $state<string | null>(null);
	let fileFilter = $state('');

	const currentFolder = $derived(findDirectory(tree, selectedDir) ?? tree);
	const immediateEntries = $derived(
		currentFolder.files
			.map((file) => entryByPath.get(file.path))
			.filter((entry): entry is ProjectEntry => entry !== undefined)
	);
	const visibleEntries = $derived.by(() => {
		const needle = fileFilter.trim().toLowerCase();
		if (needle === '') return immediateEntries;
		return immediateEntries.filter((entry) => entry.title.toLowerCase().includes(needle));
	});
	function directoryLabel(folder: WorkspaceTreeFolder): string {
		return folder.path === '' ? 'Workspace root' : folder.path;
	}

	function immediateCountLabel(folder: WorkspaceTreeFolder): string {
		if (folder.files.length === 1) return '1 file';
		return `${folder.files.length} files`;
	}

	function selectDirectory(path: string): void {
		selectedDir = path;
		selectedFileId = null;
		fileFilter = '';
	}

	/**
	 * Wide screens get the resizable split; narrow screens get one
	 * stacked column (folders, then files) so every row stays usable
	 * at phone width. Selection and filter state live above the
	 * branch, so crossing the breakpoint never loses them, and the
	 * Editor in the persistent shell is never remounted by a resize.
	 */
	let wide = $state(false);
	onMount(() => {
		try {
			const query = window.matchMedia('(min-width: 768px)');
			const sync = (): void => {
				wide = query.matches;
			};
			sync();
			query.addEventListener?.('change', sync);
			return () => query.removeEventListener?.('change', sync);
		} catch {
			return undefined;
		}
	});
</script>

{#snippet directoryPanel(scrollable: boolean)}
	<div class="flex min-h-0 flex-col bg-[var(--vael-bg-sunken)] {scrollable ? 'h-full' : ''}">
		<div class="hairline-b shrink-0 px-4 py-2">
			<h3 class="text-sm font-medium">Folders</h3>
			<p class="text-xs text-muted-foreground">Choose a folder to see its files.</p>
		</div>
		<nav
			aria-label="Directories"
			class="min-h-0 flex-1 px-2 py-2 {scrollable ? 'overflow-y-auto' : 'overflow-y-auto'}"
		>
			<ul class="flex flex-col gap-0.5">
				{#each directories as directory (directory.path || '/')}
					{@const selected = directory.path === selectedDir}
					<li>
						<Button
							variant={selected ? 'secondary' : 'ghost'}
							aria-current={selected ? 'true' : undefined}
							class="h-auto min-h-11 w-full justify-start gap-2 rounded-[var(--vael-radius-md)] px-2 py-2 text-left whitespace-normal"
							style="padding-left: calc(0.5rem + {directory.depth} * 1.5rem)"
							onclick={() => selectDirectory(directory.path)}
						>
							<FileTypeIcon
								path={directory.path === '' ? '/' : `${directory.path}/`}
								class="shrink-0 text-muted-foreground"
							/>
							<span class="min-w-0 flex-1 truncate font-mono text-[13px]">
								{directoryLabel(directory)}
							</span>
							<span class="shrink-0 text-xs text-muted-foreground">
								{immediateCountLabel(directory)}
							</span>
						</Button>
					</li>
				{/each}
			</ul>
		</nav>
	</div>
{/snippet}

{#snippet filesPanel(scrollable: boolean)}
	<div class="flex min-h-0 flex-col bg-[var(--vael-bg-surface)] {scrollable ? 'h-full' : ''}">
		<div class="hairline-b shrink-0 px-4 py-2">
			<h3 class="text-sm font-medium">Files</h3>
			<p class="text-xs text-muted-foreground">
				{#if currentFolder.path === ''}
					Files directly in the workspace root.
				{:else}
					Files directly in <span class="font-mono">{currentFolder.path}</span>.
				{/if}
			</p>
		</div>

		<div class="hairline-b relative shrink-0 px-4 py-2">
			<label class="sr-only" for="explorer-file-filter">Filter files in this folder</label>
			<Input
				id="explorer-file-filter"
				type="search"
				bind:value={fileFilter}
				placeholder="Filter files in this folder"
				class="pr-10"
				autocomplete="off"
			/>
			{#if fileFilter !== ''}
				<Button
					variant="ghost"
					size="icon-sm"
					class="absolute top-1/2 right-5 min-h-11 min-w-11 -translate-y-1/2"
					aria-label="Clear file filter"
					onclick={() => (fileFilter = '')}
				>
					<X />
				</Button>
			{/if}
		</div>

		<div class="min-h-0 flex-1 overflow-y-auto px-2 py-2">
			{#if immediateEntries.length === 0}
				<div class="flex flex-col gap-2 px-2 py-4">
					<p class="text-sm text-muted-foreground">
						No files directly in {directoryLabel(currentFolder)}.
					</p>
					{#if currentFolder.folders.length > 0}
						<p class="text-sm text-muted-foreground">Subfolders:</p>
						<ul class="flex flex-col gap-0.5" aria-label="Subfolders">
							{#each currentFolder.folders as subfolder (subfolder.path)}
								<li>
									<Button
										variant="ghost"
										size="sm"
										class="min-h-11 justify-start gap-2 px-2 font-mono text-[13px]"
										onclick={() => selectDirectory(subfolder.path)}
									>
										<FileTypeIcon path={`${subfolder.path}/`} class="text-muted-foreground" />
										{subfolder.path}
									</Button>
								</li>
							{/each}
						</ul>
					{/if}
				</div>
			{:else if visibleEntries.length === 0}
				<div class="flex flex-col items-start gap-2 px-2 py-4">
					<p class="text-sm text-muted-foreground">
						No files in {directoryLabel(currentFolder)} match “{fileFilter.trim()}”.
					</p>
					<Button variant="outline" size="sm" class="min-h-11" onclick={() => (fileFilter = '')}>
						Clear filter
					</Button>
				</div>
			{:else}
				<ul aria-label="Files in {directoryLabel(currentFolder)}" class="flex flex-col gap-0.5">
					{#each visibleEntries as entry (entry.id)}
						{@const selected = entry.id === selectedFileId}
						<li
							class="hairline-b flex items-start gap-1 px-1 py-1 last:border-b-0"
							data-vael-part="explorer-file-row"
						>
							<div class="min-w-0 flex-1">
								<Button
									variant="ghost"
									aria-current={selected ? 'true' : undefined}
									aria-label={entry.dirty ? `${entry.path}, unsaved changes` : entry.path}
									class="h-auto min-h-11 w-full justify-start gap-2 rounded-[var(--vael-radius-md)] px-2 py-2 text-left whitespace-normal focus-visible:ring-2 focus-visible:ring-ring"
									onclick={() => (selectedFileId = entry.id)}
								>
									<FileTypeIcon path={entry.path} class="shrink-0 text-muted-foreground" />
									<span class="min-w-0 flex-1 truncate font-mono text-[13px]">
										{entry.title}
									</span>
									{#if entry.dirty}
										<span class="shrink-0 text-xs">Unsaved</span>
									{/if}
								</Button>
								{#if selected}
									<p class="px-2 pb-1.5 font-mono text-xs text-muted-foreground">
										{entry.kind} · {entry.lines}
										{entry.lines === 1 ? 'line' : 'lines'} · {entry.characters}
										{entry.characters === 1 ? 'character' : 'characters'} · {entry.dirty
											? 'Unsaved changes'
											: 'Saved'}
									</p>
								{/if}
							</div>
							{#if onOpenFile}
								<Button
									size="sm"
									class="mt-1 min-h-11 shrink-0 px-3"
									aria-label={entry.dirty
										? `Open ${entry.path} in Editor, unsaved changes`
										: `Open ${entry.path} in Editor`}
									onclick={() => onOpenFile(entry.path)}
								>
									Open in Editor
								</Button>
							{:else}
								<Button
									size="sm"
									href="/"
									class="mt-1 min-h-11 shrink-0 px-3"
									aria-label={entry.dirty
										? `Open ${entry.path} in Editor, unsaved changes`
										: `Open ${entry.path} in Editor`}
								>
									Open in Editor
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</div>

		<p class="hairline-t shrink-0 px-4 py-2 text-xs text-muted-foreground">
			Opening a file goes to the Editor. Unsaved drafts in every file are kept.
		</p>
	</div>
{/snippet}

<section data-vael-part="layout-section" class="flex min-h-0 flex-1 flex-col">
	<header
		class="hairline-b relative flex items-end gap-4 px-4 pt-4 sm:px-6"
		data-vael-part="section-header"
	>
		<div class="min-w-0 pb-3">
			<h2 class="text-lg font-semibold tracking-tight">Explorer</h2>
			<p class="mt-0.5 text-sm text-muted-foreground">
				Select a folder; only the files directly in it are shown.
			</p>
		</div>
		<!-- Small spot illustration as a flourish at the end of the rule. -->
		<HeaderArt art="compass" class="ml-auto hidden h-16 w-44 sm:block" />
	</header>

	{#if wide}
		<div class="flex min-h-0 flex-1 flex-col" data-vael-part="explorer-split">
			<Resizable.PaneGroup
				direction="horizontal"
				autoSaveId="vaelstan-explorer"
				keyboardResizeBy={5}
				class="min-h-0 flex-1"
			>
				<Resizable.Pane defaultSize={35} minSize={22} maxSize={55}>
					{@render directoryPanel(true)}
				</Resizable.Pane>
				<Resizable.Handle withHandle aria-label="Resize folder and files panes" />
				<Resizable.Pane defaultSize={65} minSize={35}>
					{@render filesPanel(true)}
				</Resizable.Pane>
			</Resizable.PaneGroup>
		</div>
	{:else}
		<div class="flex min-h-0 flex-1 flex-col" data-vael-part="explorer-stacked">
			<div class="flex min-h-0 basis-[42%] flex-col overflow-hidden">
				{@render directoryPanel(true)}
			</div>
			<div class="hairline-t flex min-h-0 flex-1 flex-col">
				{@render filesPanel(true)}
			</div>
		</div>
	{/if}
</section>
