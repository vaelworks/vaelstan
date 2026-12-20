<script lang="ts" module>
	import {
		File,
		FileArchive,
		FileBraces,
		FileCode,
		FileCog,
		FileDatabase,
		FileImage,
		FileLock,
		FileSpreadsheet,
		FileText,
		Folder,
		FolderOpen,
		PaintbrushVertical,
		type LucideProps
	} from '@lucide/svelte';
	import type { FileIconKind } from '#lib/workspace/file-type.js';
	import type { Component } from 'svelte';

	/**
	 * One monochrome Lucide glyph per file type. Used directly when no
	 * bundled language artwork exists, and as the forced-colors
	 * fallback underneath it; colour comes from the caller.
	 */
	const ICON_BY_KIND: Record<FileIconKind, Component<LucideProps>> = {
		folder: Folder,
		code: FileCode,
		style: PaintbrushVertical,
		markdown: FileText,
		config: FileCog,
		lock: FileLock,
		json: FileBraces,
		spreadsheet: FileSpreadsheet,
		database: FileDatabase,
		image: FileImage,
		archive: FileArchive,
		file: File
	};
</script>

<script lang="ts">
	import { bundledFileIconId, bundledFileIconSrc, fileTypeIcon } from '#lib/workspace/file-type.js';
	import { cn } from '#lib/utils.js';

	interface Props {
		/** Workspace-relative path whose type selects the glyph. */
		path: string;
		/**
		 * Folder glyph state: when true a folder row shows the open
		 * folder glyph instead of the closed one. Folder kind only —
		 * every other kind ignores it. Defaults closed.
		 */
		folderOpen?: boolean;
		/** Colour classes (for example a muted or selected-foreground token). */
		class?: string;
	}

	let { path, folderOpen = false, class: className }: Props = $props();

	// `kind` keeps the long-standing `data-file-icon` classification;
	// `bundled` only swaps the artwork for the types that ship a
	// same-origin language icon (see `bundledFileIconId`).
	const kind = $derived(fileTypeIcon(path));
	const bundled = $derived(bundledFileIconId(path));
	const Icon = $derived(kind === 'folder' && folderOpen ? FolderOpen : ICON_BY_KIND[kind]);
</script>

<!--
	Decorative only: the filename beside the icon is the accessible
	name, so the glyph is hidden from assistive tech. The wrapper is a
	fixed 16px column so filenames align across rows. Bundled artwork
	is full-colour static SVG, so selected, dark, and light rows stay
	legible without depending on the caller's text token; under
	forced colors the Lucide fallback takes over in the system colour.
-->
<span
	data-file-icon={kind}
	data-bundled-file-icon={bundled ?? undefined}
	aria-hidden="true"
	class={cn('flex w-4 shrink-0 items-center justify-center', className)}
>
	{#if bundled}
		<img
			src={bundledFileIconSrc(bundled)}
			alt=""
			aria-hidden="true"
			width={16}
			height={16}
			draggable={false}
			class="bundled-file-icon-img size-4 shrink-0"
		/>
		<span class="bundled-file-icon-fallback">
			<Icon aria-hidden="true" class="size-4" size={16} strokeWidth={2} />
		</span>
	{:else}
		<Icon aria-hidden="true" class="size-4" size={16} strokeWidth={2} />
	{/if}
</span>

<style>
	.bundled-file-icon-fallback {
		display: none;
	}

	@media (forced-colors: active) {
		.bundled-file-icon-img {
			display: none;
		}

		.bundled-file-icon-fallback {
			display: flex;
		}
	}
</style>
