<script lang="ts">
	/**
	 * Reusable workspace file tree: real folders (shadcn-svelte
	 * Collapsible disclosures, one native button stop per visible row)
	 * over canonical workspace paths, with files showing only their
	 * names. Not a WAI-ARIA treeview: rows are buttons in nested
	 * lists, Tab walks them in reading order, and arrow keys add
	 * folder expand/collapse and row-to-row movement on top.
	 */
	import FileTypeIcon from '#lib/components/workspace/FileTypeIcon.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Collapsible from '#lib/components/ui/collapsible/index.js';
	import {
		ancestorDirectories,
		buildWorkspaceTree,
		listDirectories,
		parentDirectory,
		type WorkspaceTreeFile,
		type WorkspaceTreeFolder
	} from '#lib/workspace/tree.js';
	import { ChevronDown, ChevronRight } from '@lucide/svelte';
	import { SvelteSet } from 'svelte/reactivity';

	interface TreeFileEntry {
		path: string;
		dirty?: boolean;
	}

	interface Props {
		/** Workspace files in canonical path order, with unsaved state. */
		files: TreeFileEntry[];
		/** File open elsewhere (Editor): marked current. */
		activePath?: string | null;
		/** File selected in this tree (for example a preview): highlighted. */
		selectedPath?: string | null;
		/** Prefix for element ids (a tree may render more than once). */
		idPrefix: string;
		/** Accessible name of the tree list. */
		ariaLabel?: string;
		/** Called when a file row is activated. Folders only expand/collapse. */
		onActivateFile: (path: string) => void;
	}

	let {
		files,
		activePath = null,
		selectedPath = null,
		idPrefix,
		ariaLabel = 'Workspace files',
		onActivateFile
	}: Props = $props();

	const tree = $derived(buildWorkspaceTree(files));

	// Folders start expanded so the bundled structure is visible at
	// once; collapsing is a view choice. Opening, jumping to, or
	// selecting a file always re-expands its ancestor folders.
	// svelte-ignore state_referenced_locally
	const expanded = new SvelteSet(
		listDirectories(buildWorkspaceTree(files))
			.map((folder) => folder.path)
			.filter((path) => path !== '')
	);

	let lastFocusPath: string | null = null;
	$effect(() => {
		const focusPath = activePath ?? selectedPath;
		if (focusPath === null || focusPath === lastFocusPath) return;
		lastFocusPath = focusPath;
		for (const directory of ancestorDirectories(focusPath)) expanded.add(directory);
	});

	function setExpanded(path: string, open: boolean): void {
		if (open) expanded.add(path);
		else expanded.delete(path);
	}

	function isCurrent(path: string): boolean {
		return path === activePath || path === selectedPath;
	}

	/**
	 * Tree keyboard support on top of native button activation (Tab
	 * reaches every visible row, Enter/Space activates it): arrows
	 * move between visible rows, Right expands or enters a folder,
	 * Left collapses or returns to the parent folder, and Home/End
	 * jump to the first/last visible row.
	 */
	function handleTreeKeydown(event: KeyboardEvent): void {
		const key = event.key;
		if (!['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(key)) {
			return;
		}
		const container = event.currentTarget as HTMLElement;
		// Collapsed folder contents stay mounted but hidden; only
		// visible rows take part in arrow navigation.
		const rows = [...container.querySelectorAll<HTMLElement>('[data-tree-row]')].filter(
			(row) => row.closest('[hidden]') === null
		);
		const current = document.activeElement as HTMLElement | null;
		const index = current ? rows.indexOf(current) : -1;
		if (index === -1) return;
		const row = rows[index];
		const kind = row.getAttribute('data-tree-row-kind');
		const path = row.getAttribute('data-tree-row-path') ?? '';

		if (key === 'Home') {
			event.preventDefault();
			rows[0]?.focus();
		} else if (key === 'End') {
			event.preventDefault();
			rows[rows.length - 1]?.focus();
		} else if (key === 'ArrowDown') {
			event.preventDefault();
			rows[index + 1]?.focus();
		} else if (key === 'ArrowUp') {
			event.preventDefault();
			rows[index - 1]?.focus();
		} else if (key === 'ArrowRight' && kind === 'folder') {
			event.preventDefault();
			if (!expanded.has(path)) setExpanded(path, true);
			else rows[index + 1]?.focus();
		} else if (key === 'ArrowLeft') {
			event.preventDefault();
			if (kind === 'folder' && expanded.has(path)) {
				setExpanded(path, false);
			} else {
				const parent = parentDirectory(path);
				if (parent !== '') {
					rows
						.find(
							(candidate) =>
								candidate.getAttribute('data-tree-row-kind') === 'folder' &&
								candidate.getAttribute('data-tree-row-path') === parent
						)
						?.focus();
				}
			}
		}
	}
</script>

{#snippet fileRow(file: WorkspaceTreeFile)}
	{@const current = isCurrent(file.path)}
	<li>
		<Button
			variant="ghost"
			data-tree-row
			data-tree-row-kind="file"
			data-tree-row-path={file.path}
			aria-current={current ? 'true' : undefined}
			aria-label={file.dirty ? `${file.path}, unsaved changes` : file.path}
			class="h-auto w-full justify-start gap-2 rounded-none px-2 py-1.5 text-left font-mono text-[13px] leading-5 font-normal outline-none hover:bg-[var(--vael-bg-surface)] focus-visible:ring-2 focus-visible:ring-ring [@media(pointer:coarse)]:min-h-11 {current
				? 'bg-accent text-accent-foreground'
				: 'text-foreground'}"
			onclick={() => onActivateFile(file.path)}
		>
			<span
				aria-hidden="true"
				data-vael-current-marker={current ? 'true' : undefined}
				class="my-0.5 w-[3px] shrink-0 self-stretch rounded-none {current
					? 'bg-[var(--vael-accent-text)]'
					: 'bg-transparent'}"
			></span>
			<FileTypeIcon
				path={file.path}
				class={current ? 'text-accent-foreground' : 'text-muted-foreground'}
			/>
			<span class="min-w-0 flex-1 truncate">{file.name}</span>
			{#if file.dirty}
				<span aria-hidden="true" class="ml-auto size-1.5 shrink-0 rounded-full bg-primary"></span>
			{/if}
		</Button>
	</li>
{/snippet}

{#snippet folderRows(folder: WorkspaceTreeFolder)}
	{#each folder.folders as subfolder (subfolder.path)}
		{@const isExpanded = expanded.has(subfolder.path)}
		<li>
			<Collapsible.Root
				open={isExpanded}
				onOpenChange={(open: boolean) => setExpanded(subfolder.path, open)}
			>
				<Collapsible.Trigger>
					{#snippet child({ props })}
						<Button
							{...props}
							variant="ghost"
							data-tree-row
							data-tree-row-kind="folder"
							data-tree-row-path={subfolder.path}
							aria-label={`${subfolder.path} folder`}
							class="h-auto w-full justify-start gap-1.5 rounded-none px-1 py-1.5 text-left font-mono text-[13px] leading-5 font-normal outline-none hover:bg-[var(--vael-bg-surface)] focus-visible:ring-2 focus-visible:ring-ring [@media(pointer:coarse)]:min-h-11"
						>
							{#if isExpanded}
								<ChevronDown aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
							{:else}
								<ChevronRight aria-hidden="true" class="size-4 shrink-0 text-muted-foreground" />
							{/if}
							<FileTypeIcon
								path={`${subfolder.path}/`}
								folderOpen={isExpanded}
								class="text-muted-foreground"
							/>
							<span class="min-w-0 flex-1 truncate">{subfolder.name}</span>
						</Button>
					{/snippet}
				</Collapsible.Trigger>
				<Collapsible.Content hiddenUntilFound={false}>
					{#if isExpanded}
						<ul
							id="{idPrefix}-folder-{subfolder.path.replaceAll('/', '-')}-children"
							aria-label={`${subfolder.path} folder contents`}
							class="ml-5 flex flex-col gap-0.5 border-l border-[var(--vael-border-default)] pl-2"
						>
							{@render folderRows(subfolder)}
							{#each subfolder.files as file (file.path)}
								{@render fileRow(file)}
							{/each}
						</ul>
					{/if}
				</Collapsible.Content>
			</Collapsible.Root>
		</li>
	{/each}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div onkeydown={handleTreeKeydown}>
	<ul aria-label={ariaLabel} class="flex flex-col gap-0.5">
		{@render folderRows(tree)}
		{#each tree.files as file (file.path)}
			{@render fileRow(file)}
		{/each}
	</ul>
</div>
