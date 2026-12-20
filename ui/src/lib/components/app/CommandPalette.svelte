<script lang="ts">
	import * as Command from '#lib/components/ui/command/index.js';
	import type { WorkspaceController } from '#lib/workspace/controller.svelte.js';
	import type { DiagnosticsDockTab } from '#lib/shell-context.js';
	import { saveShortcutLabel } from '#lib/keyboard/shortcuts.js';
	import { THEME_PICKER_SECTIONS, type ThemeOption } from '#lib/theme.js';
	import { tick } from 'svelte';

	interface PaletteRoute {
		/** Visible command label. */
		label: string;
		/** Real client route this command navigates to. */
		href: string;
		/** Extra search terms (aliases, section names). */
		keywords?: string[];
	}

	interface Props {
		/** Whether the palette dialog is open. */
		open?: boolean;
		/** Workspace state: file list and current dirty state. */
		workspace: WorkspaceController;
		/** Element to return focus to when the palette closes without an action. */
		opener?: HTMLElement | null;
		/** Open a workspace file (shell navigates home first when needed). */
		onOpenFile: (path: string) => void | Promise<void>;
		/** Save the active workspace file. */
		onSaveActiveFile: () => void;
		/** Open the global diagnostics dock, optionally on a tab. */
		onOpenDiagnostics: (tab?: DiagnosticsDockTab) => void;
		/** Open the app-wide global settings sheet. */
		onOpenGlobalSettings: () => void;
		/** Open the local profile form (display name and portrait). */
		onOpenProfile?: () => void;
		/** Open personal settings for the local profile. */
		onOpenPersonalSettings?: () => void;
		/** Open the read-only application defaults preview. */
		onOpenApplicationDefaults?: () => void;
		/** Current theme preference (`system` or a shared theme id). */
		themeValue?: string;
		/**
		 * Apply a theme immediately through the shell's one theme-change
		 * path. Unlike the staged appearance picker (select, then Apply),
		 * choosing a theme here commits at once and never navigates.
		 */
		onThemeChange?: (value: string) => void;
	}

	let {
		open = $bindable(false),
		workspace,
		opener = null,
		onOpenFile,
		onSaveActiveFile,
		onOpenDiagnostics,
		onOpenGlobalSettings,
		onOpenProfile,
		onOpenPersonalSettings,
		onOpenApplicationDefaults,
		themeValue = 'system',
		onThemeChange
	}: Props = $props();

	/**
	 * Every route the shell actually serves, grouped as in the header.
	 * Keywords carry the meaningful aliases a person would type for the
	 * page (what it edits or shows), not just its URL segments.
	 */
	const ROUTES: PaletteRoute[] = [
		{ label: 'Editor', href: '/', keywords: ['workspace', 'files', 'edit', 'documents'] },
		{ label: 'Logs', href: '/logs', keywords: ['activity', 'log', 'output'] },
		{
			label: 'Diagnostics',
			href: '/diagnostics',
			keywords: ['metrics', 'traces', 'errors', 'health', 'observability']
		},
		{ label: 'Chat', href: '/chat', keywords: ['messages', 'conversation', 'assistant'] },
		{ label: 'Dashboard', href: '/dashboard', keywords: ['widgets', 'yaml', 'home', 'start page'] },
		{ label: 'Components', href: '/components', keywords: ['index', 'catalogue', 'controls'] },
		{
			label: 'Components: Forms',
			href: '/components/forms',
			keywords: ['notebook entry', 'new entry', 'create entry', 'edit entry', 'title', 'place']
		},
		{
			label: 'Components: Lists & dialogs',
			href: '/components/lists',
			keywords: ['lists', 'dialogs', 'notebook index', 'entries', 'table', 'search entries']
		},
		{
			label: 'Components: Inputs',
			href: '/components/inputs',
			keywords: ['input', 'fields', 'text', 'controls']
		},
		{
			label: 'Components: Validation',
			href: '/components/validation',
			keywords: ['validation', 'invalid', 'required', 'email', 'error messages', 'form errors']
		},
		{
			label: 'Components: Feedback',
			href: '/components/feedback',
			keywords: ['feedback', 'alerts', 'status', 'toasts']
		},
		{
			label: 'Components: Navigation',
			href: '/components/navigation',
			keywords: ['navigation', 'menus', 'tabs', 'links']
		},
		{
			label: 'Components: Charts',
			href: '/components/charts',
			keywords: ['charts', 'graphs', 'data visualisation']
		},
		{
			label: 'Components: AI elements',
			href: '/components/ai',
			keywords: ['ai', 'file', 'tree', 'local demo', 'bundled files']
		},
		{
			label: 'Components: Calendar',
			href: '/components/calendar',
			keywords: ['calendar', 'events', 'schedule', 'agenda']
		},
		{
			label: 'Components: Data grid',
			href: '/components/data-grid',
			keywords: ['table', 'grid', 'records', 'virtual', 'scroll']
		},
		{
			label: 'Layouts overview',
			href: '/layouts/overview',
			keywords: ['layouts', 'overview', 'shell']
		},
		{
			label: 'Layouts explorer',
			href: '/layouts/explorer',
			keywords: ['layouts', 'explorer', 'folders', 'files']
		},
		{
			label: 'Layouts workbench',
			href: '/layouts/workbench',
			keywords: ['layouts', 'workbench', 'panels']
		},
		{ label: 'Appearance', href: '/appearance', keywords: ['theme', 'palette', 'editor palette'] },
		{
			label: 'Admin Panel',
			href: '/admin',
			keywords: ['admin', 'rbac', 'users', 'roles', 'policies', 'audit log', 'system health']
		},
		{
			label: 'Sign-in demo — local fictional',
			href: '/sign-in',
			keywords: ['local', 'demo', 'fictional', 'not a real sign-in', 'invented accounts']
		}
	];

	/** Search terms for one theme/group row: label, id, group, mode, swatch names. */
	function themeKeywords(option: ThemeOption): string[] {
		return [
			`theme ${option.label}`,
			option.label,
			option.value,
			option.group ?? 'system',
			option.mode ?? 'dark light system',
			...option.swatches.map((swatch) => swatch.name)
		];
	}

	const DOCK_TABS: { label: string; tab: DiagnosticsDockTab }[] = [
		{ label: 'Open diagnostics dock — Logs', tab: 'logs' },
		{ label: 'Open diagnostics dock — Traces', tab: 'traces' },
		{ label: 'Open diagnostics dock — Metrics', tab: 'metrics' },
		{ label: 'Open diagnostics dock — Errors', tab: 'errors' }
	];

	let search = $state('');
	let inputElement = $state<HTMLInputElement | null>(null);
	/** Set when a chosen command moves focus itself (navigation, file
	    open, another dialog); the palette must then not steal it back. */
	let suppressFocusReturn = false;
	let wasOpen = false;

	// Fresh search per opening; on a plain close (Escape/overlay) focus
	// returns to the element that opened the palette, so keyboard users
	// resume where they were — including inside an underlying dialog,
	// which stays open underneath (nested Escape closes only this layer).
	$effect(() => {
		const isOpen = open;
		if (isOpen) {
			search = '';
			suppressFocusReturn = false;
			// The dialog container takes initial focus from Bits; move
			// it to the search input explicitly so typing lands in the
			// filter in every engine, not just where autofocus races win.
			void tick().then(() => inputElement?.focus());
		} else if (wasOpen) {
			const target = suppressFocusReturn ? null : opener;
			void tick().then(() => {
				if (target !== null && target.isConnected && !target.hasAttribute('inert')) {
					target.focus();
				}
			});
		}
		wasOpen = isOpen;
	});

	/** Close, let this layer unmount, then run the chosen command. */
	async function runAfterClose(action: () => void | Promise<void>): Promise<void> {
		suppressFocusReturn = true;
		open = false;
		await tick();
		await action();
	}
</script>

<Command.Dialog
	bind:open
	title="Command palette"
	description="Search for a command to run, a view to open, or a workspace file."
	class="top-16 sm:top-1/4"
>
	<div data-vael-command-palette class="contents">
		<Command.Input
			bind:value={search}
			bind:ref={inputElement}
			aria-label="Search commands"
			placeholder="Search commands…"
		/>
		<Command.List>
			<Command.Empty>No commands match your search.</Command.Empty>

			<Command.Group heading="Go to">
				{#each ROUTES as route (route.href)}
					<Command.LinkItem
						value={`go-${route.href}`}
						href={route.href}
						keywords={route.keywords}
						onSelect={() => runAfterClose(() => {})}
					>
						{route.label}
					</Command.LinkItem>
				{/each}
			</Command.Group>

			<Command.Group heading="Workspace files">
				{#each workspace.fileEntries as file (file.path)}
					<Command.Item
						value={`file-${file.path}`}
						keywords={[file.path]}
						data-checked={file.path === workspace.activePath ? true : undefined}
						onSelect={() => runAfterClose(() => onOpenFile(file.path))}
					>
						<span class="min-w-0 truncate">{file.path}</span>
						{#if file.path !== workspace.activePath && file.dirty}
							<span class="ml-auto shrink-0 text-xs text-muted-foreground">Unsaved</span>
						{/if}
					</Command.Item>
				{/each}
			</Command.Group>

			<Command.Group heading="Actions">
				<Command.Item
					value="action-save-file"
					keywords={['save', 'current', 'file']}
					disabled={!workspace.dirtyPaths.has(workspace.activePath)}
					onSelect={() => runAfterClose(onSaveActiveFile)}
				>
					Save current file
					<Command.Shortcut>{saveShortcutLabel()}</Command.Shortcut>
				</Command.Item>
				{#each DOCK_TABS as entry (entry.tab)}
					<Command.Item
						value={`action-diagnostics-${entry.tab}`}
						keywords={['diagnostics', 'dock', 'logs', 'traces', 'metrics', 'errors']}
						onSelect={() => runAfterClose(() => onOpenDiagnostics(entry.tab))}
					>
						{entry.label}
					</Command.Item>
				{/each}
				<Command.Item
					value="action-global-settings"
					keywords={['settings', 'global', 'cog', 'artwork', 'status', 'bar']}
					onSelect={() => runAfterClose(onOpenGlobalSettings)}
				>
					Open global settings
				</Command.Item>
				{#if onOpenProfile}
					<Command.Item
						value="action-edit-local-profile"
						keywords={[
							'profile',
							'local profile',
							'display name',
							'name',
							'portrait',
							'avatar',
							'this browser only'
						]}
						onSelect={() => runAfterClose(() => onOpenProfile?.())}
					>
						<span class="min-w-0 truncate">Edit local profile — name and portrait</span>
						<span class="ml-auto shrink-0 text-xs text-muted-foreground">This browser only</span>
					</Command.Item>
				{/if}
				{#if onOpenPersonalSettings}
					<Command.Item
						value="action-open-personal-settings"
						keywords={[
							'personal settings',
							'settings',
							'local profile',
							'theme',
							'editor palette',
							'density',
							'motion',
							'this browser only'
						]}
						onSelect={() => runAfterClose(() => onOpenPersonalSettings?.())}
					>
						<span class="min-w-0 truncate">Open personal settings</span>
						<span class="ml-auto shrink-0 text-xs text-muted-foreground">This browser only</span>
					</Command.Item>
				{/if}
				{#if onOpenApplicationDefaults}
					<Command.Item
						value="action-application-defaults-preview"
						keywords={[
							'application defaults',
							'defaults preview',
							'read-only',
							'local defaults',
							'new profile defaults'
						]}
						onSelect={() => runAfterClose(() => onOpenApplicationDefaults?.())}
					>
						<span class="min-w-0 truncate">Preview application defaults — read-only</span>
					</Command.Item>
				{/if}
			</Command.Group>

			{#each THEME_PICKER_SECTIONS as section (section.id)}
				<Command.Group heading={`Themes · ${section.label}`} value={`themes-${section.id}`}>
					{#each section.options as option (option.value)}
						{@const isCurrent = option.value === themeValue}
						<Command.Item
							value={`theme-${option.value}`}
							keywords={themeKeywords(option)}
							data-checked={isCurrent ? true : undefined}
							aria-current={isCurrent ? 'true' : undefined}
							onSelect={() => runAfterClose(() => onThemeChange?.(option.value))}
						>
							<span class="min-w-0 truncate">Theme: {option.label}</span>
							{#if isCurrent}
								<span class="ml-auto shrink-0 text-xs text-muted-foreground">Current</span>
							{:else}
								<span class="ml-auto shrink-0 text-xs text-muted-foreground">
									{option.mode === null
										? 'Dark / light'
										: option.mode === 'dark'
											? 'Dark'
											: 'Light'}
								</span>
							{/if}
						</Command.Item>
					{/each}
				</Command.Group>
			{/each}
		</Command.List>
	</div>
</Command.Dialog>
