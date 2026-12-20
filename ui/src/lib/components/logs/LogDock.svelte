<script lang="ts">
	import {
		LEVEL_RANK,
		formatLogTime,
		logSegmentStyle,
		plainLogLine,
		type CaptureLevel,
		type ViewerLevel
	} from '#lib/logs/client.js';
	import type { LogsController, LogViewEntry } from '#lib/logs/controller.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import {
		ArrowDownToLine,
		Check,
		ChevronDown,
		Copy,
		Eraser,
		Pause,
		Play,
		X
	} from '@lucide/svelte';
	import { cn } from '#lib/utils.js';
	import { onMount } from 'svelte';

	interface Props {
		controller: LogsController;
		onClose: () => void;
		/** Extra classes for the dock section (route page stretches it full-height). */
		class?: string;
		/**
		 * Compact chrome for the diagnostics dock sheet: the explanatory
		 * caption stays available to assistive tech but takes no vertical
		 * space, and button labels collapse to icons on narrow widths so
		 * several log rows remain visible in the sheet's short height.
		 */
		compact?: boolean;
	}

	let { controller, onClose, class: className, compact = false }: Props = $props();

	const CAPTURE_OPTIONS: { value: CaptureLevel; label: string }[] = [
		{ value: 'off', label: 'Off' },
		{ value: 'error', label: 'Error' },
		{ value: 'warn', label: 'Warn' },
		{ value: 'info', label: 'Info' },
		{ value: 'debug', label: 'Debug' },
		{ value: 'trace', label: 'Trace' }
	];
	const VIEWER_OPTIONS: { value: ViewerLevel; label: string }[] = [
		{ value: 'all', label: 'All levels' },
		{ value: 'error', label: 'Error and above' },
		{ value: 'warn', label: 'Warn and above' },
		{ value: 'info', label: 'Info and above' },
		{ value: 'debug', label: 'Debug and above' },
		{ value: 'trace', label: 'Trace only' }
	];
	const LEVEL_CLASS: Record<string, string> = {
		error: 'text-[var(--vael-status-danger)]',
		warn: 'text-[var(--vael-status-warn)]',
		info: 'text-[var(--vael-status-info)]',
		debug: 'text-muted-foreground',
		trace: 'text-muted-foreground'
	};

	let filterText = $state('');
	let viewerLevel = $state<ViewerLevel>('all');
	// Writable derived: mirrors the server capture level until the user
	// picks another value; applying a change is still explicit.
	let captureChoice = $derived<CaptureLevel>(controller.captureLevel);
	let following = $state(true);
	let copyStatus = $state<string | null>(null);
	let applying = $state(false);
	let scrollerElement = $state<HTMLDivElement | null>(null);
	let sectionElement = $state<HTMLElement | null>(null);

	/** Bits popups (Select menus) that must dismiss before this dock closes. */
	const POPUP_LAYER_SELECTOR =
		'[data-slot="select-content"][data-state="open"],' +
		'[data-slot="dropdown-menu-content"][data-state="open"],' +
		'[data-slot="dropdown-menu-sub-content"][data-state="open"],' +
		'[data-slot="alert-dialog-content"][data-state="open"]';

	function hasOpenPopupLayer(): boolean {
		return document.querySelector(POPUP_LAYER_SELECTOR) !== null;
	}

	// Both the plain disabled state and a terminal error (e.g. no backend
	// at this origin) leave nothing to control: stream controls disable
	// instead of offering Pause/Follow against a dead connection.
	const disabled = $derived(controller.status === 'disabled' || controller.status === 'error');
	const paused = $derived(controller.status === 'paused' || controller.status === 'idle');

	function entryMatches(entry: LogViewEntry): boolean {
		if (entry.type === 'gap') return true;
		const { record } = entry;
		if (viewerLevel !== 'all' && LEVEL_RANK[record.level] < LEVEL_RANK[viewerLevel]) {
			return false;
		}
		const needle = filterText.trim().toLowerCase();
		if (needle === '') return true;
		const haystack = [
			record.target,
			record.level,
			record.message,
			...Object.entries(record.fields).map(([key, value]) => `${key}=${String(value)}`)
		]
			.join(' ')
			.toLowerCase();
		return haystack.includes(needle);
	}

	const visibleEntries = $derived(controller.entries.filter(entryMatches));
	const lastVisible = $derived(visibleEntries[visibleEntries.length - 1]);

	// Follow only while asked to: new lines scroll to the bottom, but
	// scrolling up turns Follow off instead of fighting the reader.
	$effect(() => {
		void lastVisible?.id;
		void following;
		if (scrollerElement && following) {
			scrollerElement.scrollTop = scrollerElement.scrollHeight;
		}
	});

	function handleScroll(): void {
		const el = scrollerElement;
		if (!el) return;
		following = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
	}

	function fieldSuffix(entry: Extract<LogViewEntry, { type: 'log' }>): string {
		return Object.entries(entry.record.fields)
			.map(([key, value]) => ` ${key}=${String(value)}`)
			.join('');
	}

	function gapText(entry: Extract<LogViewEntry, { type: 'gap' }>): string {
		return `— missing seq ${entry.from}–${entry.to} (${entry.reason}) —`;
	}

	async function copyVisible(): Promise<void> {
		copyStatus = null;
		const text = visibleEntries
			.map((entry) => (entry.type === 'gap' ? gapText(entry) : plainLogLine(entry.record)))
			.join('\n');
		if (text.trim() === '') {
			copyStatus = 'Nothing to copy.';
			return;
		}
		try {
			if (!navigator.clipboard?.writeText) throw new Error('clipboard unavailable');
			await navigator.clipboard.writeText(text);
			copyStatus = 'Copied.';
		} catch {
			copyStatus = 'Copy failed — select the text manually.';
		}
	}

	async function applyCapture(): Promise<void> {
		if (applying || disabled) return;
		applying = true;
		try {
			await controller.applyCaptureLevel(captureChoice);
		} finally {
			applying = false;
		}
	}

	function togglePaused(): void {
		if (disabled) return;
		if (paused) controller.resume();
		else controller.pause();
	}

	/**
	 * Scoped Escape (registered on this section element only — no window
	 * listeners): while a nested bits popup is open, its own escape layer
	 * dismisses it and this handler steps aside; otherwise the press
	 * closes this surface. Bits layers resolve topmost-first at the
	 * document, so one physical Escape press dismisses exactly one
	 * layer — never the popup and the sheet together.
	 */
	function handleSectionKeydown(event: KeyboardEvent): void {
		if (event.key !== 'Escape') return;
		if (hasOpenPopupLayer()) return;
		onClose();
	}

	onMount(() => {
		const element = sectionElement;
		if (element === null) return;
		element.addEventListener('keydown', handleSectionKeydown);
		return () => element.removeEventListener('keydown', handleSectionKeydown);
	});
</script>

<section
	bind:this={sectionElement}
	id="log-dock"
	data-vael-part="logs"
	aria-label="Server logs"
	class={cn(
		'hairline-t flex shrink-0 flex-col bg-[var(--vael-bg-sunken)]',
		className ?? 'h-64 max-h-[52dvh]'
	)}
>
	<div class="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 px-3 pt-2">
		<h2 class="text-sm font-semibold">Logs</h2>
		<p class="text-xs text-muted-foreground {compact ? 'max-sm:sr-only' : ''}" aria-live="polite">
			{#if controller.status === 'error'}
				Unavailable
			{:else if disabled}
				Unavailable
			{:else if controller.status === 'live'}
				Capture: {controller.captureLevel}
			{:else if paused}
				Paused · capture {controller.captureLevel}
			{:else}
				Connecting…
			{/if}
		</p>
		<div class="ml-auto flex flex-wrap items-center gap-1.5">
			<Button
				variant="outline"
				size="sm"
				class="h-11 min-h-11 px-3"
				{disabled}
				aria-label="Follow"
				aria-pressed={following}
				onclick={() => (following = !following)}
			>
				<ArrowDownToLine />
				<span class={compact ? 'max-sm:sr-only' : undefined}>Follow</span>
			</Button>
			<Button
				variant="outline"
				size="sm"
				class="h-11 min-h-11 px-3"
				{disabled}
				aria-label={paused ? 'Resume' : 'Pause'}
				onclick={togglePaused}
			>
				{#if paused}
					<Play />
					<span class={compact ? 'max-sm:sr-only' : undefined}>Resume</span>
				{:else}
					<Pause />
					<span class={compact ? 'max-sm:sr-only' : undefined}>Pause</span>
				{/if}
			</Button>
			<Button
				variant="ghost"
				size="sm"
				class="h-11 min-h-11 px-3"
				{disabled}
				aria-label="Copy"
				onclick={copyVisible}
			>
				{#if copyStatus === 'Copied.'}
					<Check />
				{:else}
					<Copy />
				{/if}
				<span class={compact ? 'max-sm:sr-only' : undefined}>Copy</span>
			</Button>
			<Button
				variant="ghost"
				size="sm"
				class="h-11 min-h-11 px-3"
				disabled={disabled || controller.entries.length === 0}
				aria-label="Clear view"
				title="Clear the view only — server history is unchanged"
				onclick={() => controller.clearView()}
			>
				<Eraser />
				<span class={compact ? 'max-sm:sr-only' : undefined}>Clear view</span>
			</Button>
			<Button
				variant="ghost"
				size="icon-sm"
				class="h-11 min-h-11 min-w-11"
				aria-label="Close logs"
				onclick={onClose}
			>
				<X />
			</Button>
		</div>
	</div>

	<div class="flex shrink-0 flex-wrap items-end gap-x-3 gap-y-2 px-3 pt-1.5 pb-2">
		<span class="flex min-w-0 items-center gap-2 {compact ? 'flex-1 basis-36' : ''}">
			<Label
				for="log-filter"
				class="text-xs text-muted-foreground {compact ? 'max-sm:sr-only' : ''}"
			>
				Filter shown logs
			</Label>
			<Input
				id="log-filter"
				type="search"
				bind:value={filterText}
				{disabled}
				placeholder="Text, target, or field"
				class={compact ? 'h-11 min-h-11 min-w-0 flex-1' : 'h-11 min-h-11 w-44'}
			/>
		</span>
		<span class="flex items-center gap-2">
			<Label
				for="log-viewer-level"
				class="text-xs text-muted-foreground {compact ? 'max-sm:sr-only' : ''}"
			>
				Show
			</Label>
			<Select.Root
				type="single"
				bind:value={viewerLevel}
				{disabled}
				onValueChange={(value: string) => (viewerLevel = value as ViewerLevel)}
			>
				<Select.Trigger
					id="log-viewer-level"
					size="sm"
					class={compact ? 'h-11 min-h-11 w-36' : 'h-11 min-h-11 w-40'}
					aria-label="Show minimum severity: {VIEWER_OPTIONS.find((o) => o.value === viewerLevel)
						?.label}"
				>
					{VIEWER_OPTIONS.find((o) => o.value === viewerLevel)?.label}
				</Select.Trigger>
				<Select.Content>
					{#each VIEWER_OPTIONS as option (option.value)}
						<Select.Item value={option.value} label={option.label} class="min-h-11">
							{option.label}
						</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</span>
		{#if compact}
			<DropdownMenu.Root>
				<DropdownMenu.Trigger>
					{#snippet child({ props })}
						<Button
							variant="outline"
							size="sm"
							class="h-11 min-h-11 px-3"
							{disabled}
							aria-label="Server capture level: {captureChoice}. Open capture level menu"
							{...props}
						>
							{CAPTURE_OPTIONS.find((o) => o.value === captureChoice)?.label}
							<ChevronDown />
						</Button>
					{/snippet}
				</DropdownMenu.Trigger>
				<DropdownMenu.Content align="end">
					<DropdownMenu.Group>
						<DropdownMenu.Label>Capture level (server)</DropdownMenu.Label>
						<DropdownMenu.RadioGroup bind:value={captureChoice}>
							{#each CAPTURE_OPTIONS as option (option.value)}
								<DropdownMenu.RadioItem value={option.value} class="min-h-11">
									{option.label}
								</DropdownMenu.RadioItem>
							{/each}
						</DropdownMenu.RadioGroup>
					</DropdownMenu.Group>
					<DropdownMenu.Separator />
					<DropdownMenu.Item
						class="min-h-11"
						disabled={disabled || applying || captureChoice === controller.captureLevel}
						onSelect={() => void applyCapture()}
					>
						Apply capture
					</DropdownMenu.Item>
				</DropdownMenu.Content>
			</DropdownMenu.Root>
		{:else}
			<span class="flex items-center gap-2">
				<Label for="log-capture-level" class="text-xs text-muted-foreground">
					Capture level (server)
				</Label>
				<Select.Root
					type="single"
					bind:value={captureChoice}
					{disabled}
					onValueChange={(value: string) => (captureChoice = value as CaptureLevel)}
				>
					<Select.Trigger
						id="log-capture-level"
						size="sm"
						class="h-11 min-h-11 w-32"
						aria-label="Server capture level: {captureChoice}"
					>
						{CAPTURE_OPTIONS.find((o) => o.value === captureChoice)?.label}
					</Select.Trigger>
					<Select.Content>
						{#each CAPTURE_OPTIONS as option (option.value)}
							<Select.Item value={option.value} label={option.label} class="min-h-11">
								{option.label}
							</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</span>
			<Button
				size="sm"
				class="h-11 min-h-11 px-3"
				disabled={disabled || applying || captureChoice === controller.captureLevel}
				onclick={applyCapture}
			>
				Apply capture
			</Button>
		{/if}
		<p class={compact ? 'sr-only' : 'w-full text-xs text-muted-foreground'}>
			The filter and Show level change only this view. Capture level changes what the server
			records.
		</p>
		{#if copyStatus !== null}
			<p class="text-xs text-muted-foreground" aria-live="polite">{copyStatus}</p>
		{/if}
	</div>

	{#if controller.errorMessage !== null && !disabled}
		<div
			role="alert"
			class="hairline-t shrink-0 bg-[var(--vael-status-danger-tint)] px-3 py-1.5 text-xs text-[var(--vael-status-danger)]"
		>
			{controller.errorMessage}
		</div>
	{/if}

	<div
		bind:this={scrollerElement}
		role="log"
		aria-label="Server log entries"
		class="min-h-0 flex-1 overflow-y-auto px-3 py-2"
		onscroll={handleScroll}
	>
		{#if controller.status === 'error'}
			<div class="space-y-1 py-2 text-sm text-muted-foreground">
				<p>{controller.errorMessage ?? 'The local server is not reachable.'}</p>
				<p>
					Nothing is retrying in the background. Serve this build through the local server, or use
					the static preview build’s local activity.
				</p>
			</div>
		{:else if disabled}
			<div class="space-y-1 py-2 text-sm text-muted-foreground">
				<p>Log streaming is not enabled on this server.</p>
				<p>Restart it with VAELSTAN_OBS_ENABLED=1 to enable the log tail.</p>
			</div>
		{:else if controller.entries.length === 0}
			<p class="py-2 text-sm text-muted-foreground">
				{controller.status === 'connecting' ? 'Connecting…' : 'No log entries yet.'}
			</p>
		{:else if visibleEntries.length === 0}
			<p class="py-2 text-sm text-muted-foreground">No entries match the filter.</p>
		{:else}
			<div class="font-mono text-xs leading-5 break-words whitespace-pre-wrap select-text">
				{#each visibleEntries as entry (entry.id)}
					{#if entry.type === 'gap'}
						<p
							class="border-y border-dashed border-[var(--vael-border-default)] py-0.5 text-center text-[var(--vael-status-warn)]"
							role="alert"
						>
							{gapText(entry)}
						</p>
					{:else}
						<p title={entry.record.traceId ? `trace ${entry.record.traceId}` : undefined}>
							<span class="text-muted-foreground">{formatLogTime(entry.record.tsMs)}</span>
							<span class="{LEVEL_CLASS[entry.record.level]} uppercase">
								{entry.record.level}
							</span>
							<span class="text-muted-foreground">{entry.record.target}</span>
							{#each entry.record.segments as segment, segmentIndex (segmentIndex)}<span
									style={logSegmentStyle(segment)}
								>
									{segment.text}
								</span>{/each}{fieldSuffix(entry)}
						</p>
					{/if}
				{/each}
			</div>
		{/if}
	</div>
</section>
