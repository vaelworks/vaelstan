<script lang="ts">
	import { AVATAR_PORTRAITS, type AvatarPortrait } from '#lib/account/avatars.js';
	import type { PersonalSettingsController } from '#lib/account/controller.svelte.js';
	import LocalAvatar from '#lib/components/account/LocalAvatar.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { MAX_DISPLAY_NAME_LENGTH } from '#lib/account/settings.js';
	import { Check } from '@lucide/svelte';

	interface Props {
		/** Whether the profile dialog is open. */
		open?: boolean;
		/** Shared personal-settings state owned by the page. */
		controller: PersonalSettingsController;
		/**
		 * CSS selector for the element to focus on close instead of the (possibly removed)
		 * element that opened the dialog — e.g. the persistent account
		 * trigger when opened from a menu item or the command palette.
		 */
		closeFocusSelector?: string;
	}

	let { open = $bindable(false), controller, closeFocusSelector }: Props = $props();

	/** Return focus to `closeFocusSelector` on close when the caller named one. */
	function handleCloseAutoFocus(event: Event): void {
		if (!closeFocusSelector) return;
		event.preventDefault();
		document.querySelector<HTMLElement>(closeFocusSelector)?.focus();
	}

	// The name is edited as a draft and applied on Save, so Esc/dialog
	// close discards a half-typed name. Portrait picks apply at once.
	let draftName = $state('');

	// Roving tab stop for the portrait grid: arrow keys move focus between
	// portraits (see handlePortraitKeydown) without selecting, Enter/Space
	// activate the focused portrait through the native button, and Tab
	// enters the grid at the currently selected portrait and leaves it
	// after that single stop. Opening the dialog resets the stop to the
	// selected portrait.
	let activePortraitId = $state<string | null>(null);

	$effect(() => {
		if (open) {
			draftName = controller.settings.displayName;
			activePortraitId = controller.portrait.id;
		}
	});

	/** Portrait holding the grid's single tab stop. */
	const activePortrait = $derived(activePortraitId ?? controller.portrait.id);

	const nameChanged = $derived(draftName.trim() !== controller.settings.displayName);

	function saveName(): void {
		controller.setDisplayName(draftName);
		open = false;
	}

	/** Picker groups in display order: the party portraits first, then the remaining categories in manifest order. */
	const portraitGroups = $derived.by(() => {
		const groups: { category: string; portraits: AvatarPortrait[] }[] = [];
		for (const portrait of AVATAR_PORTRAITS) {
			const existing = groups.find((group) => group.category === portrait.category);
			if (existing) existing.portraits.push(portrait);
			else groups.push({ category: portrait.category, portraits: [portrait] });
		}
		return groups.sort(
			(a, b) => Number(b.category === 'Party portraits') - Number(a.category === 'Party portraits')
		);
	});

	/** Stable element id for a picker group label. */
	function groupLabelId(category: string): string {
		const slug = category
			.toLowerCase()
			.replace(/[^a-z0-9]+/g, '-')
			.replace(/^-+|-+$/g, '');
		return `profile-portrait-group-${slug}`;
	}

	/**
	 * Columns actually rendered in one portrait grid, measured from the
	 * first row's layout position so Up/Down follow the responsive grid
	 * (4 columns narrow, 6 wider). Falls back to the stylesheet breakpoint
	 * when layout is unavailable (no-layout test environments).
	 */
	function gridColumns(buttons: HTMLElement[]): number {
		if (buttons.length === 0) return 1;
		const firstTop = buttons[0].offsetTop;
		const measured = buttons.filter((button) => button.offsetTop === firstTop).length;
		if (measured > 1 && measured < buttons.length) return measured;
		if (buttons.length === 1) return 1;
		return Math.min(buttons.length, window.innerWidth >= 420 ? 6 : 4);
	}

	/**
	 * Arrow-key navigation across the portrait grids. Left/Right move one
	 * portrait (wrapping to the next/previous row and across the group
	 * boundary), Up/Down move by the grid's actual column count and cross
	 * into the adjacent group at the same column (clamped to that row).
	 * Focus only ever moves — selection still happens solely through the
	 * native button activation (Enter/Space/click) — and the newly focused
	 * portrait scrolls into view inside the dialog. All other keys
	 * (including Tab and Escape) are left untouched.
	 */
	function handlePortraitKeydown(event: KeyboardEvent): void {
		if (
			event.key !== 'ArrowLeft' &&
			event.key !== 'ArrowRight' &&
			event.key !== 'ArrowUp' &&
			event.key !== 'ArrowDown'
		) {
			return;
		}
		const target = event.target;
		if (!(target instanceof HTMLElement)) return;
		const current = target.closest<HTMLElement>('[data-vael-avatar-option]');
		if (!current) return;
		const dialog = current.closest<HTMLElement>('[data-vael-part="profile-dialog"]');
		if (!dialog) return;
		const flat = [...dialog.querySelectorAll<HTMLElement>('[data-vael-avatar-option]')];
		const flatIndex = flat.indexOf(current);
		if (flatIndex < 0) return;
		event.preventDefault();

		// Partition the flat list into its rendered group grids, in order.
		const grids: HTMLElement[][] = [];
		for (const button of flat) {
			const grid = button.closest<HTMLElement>('[data-vael-portrait-grid]');
			const last = grids[grids.length - 1];
			if (grid && last && last[0].closest<HTMLElement>('[data-vael-portrait-grid]') === grid) {
				last.push(button);
			} else {
				grids.push([button]);
			}
		}
		const gridIndex = grids.findIndex((buttons) => buttons.includes(current));
		const buttons = grids[gridIndex] ?? [current];
		const localIndex = buttons.indexOf(current);
		const columns = gridColumns(buttons);
		let next: HTMLElement | undefined;

		if (event.key === 'ArrowRight') {
			next = flat[flatIndex + 1];
		} else if (event.key === 'ArrowLeft') {
			next = flat[flatIndex - 1];
		} else if (event.key === 'ArrowDown') {
			next =
				buttons[localIndex + columns] ??
				grids[gridIndex + 1]?.[
					Math.min(localIndex % columns, (grids[gridIndex + 1]?.length ?? 1) - 1)
				];
		} else {
			const previousGrid = grids[gridIndex - 1];
			if (localIndex - columns >= 0) {
				next = buttons[localIndex - columns];
			} else if (previousGrid) {
				const prevColumns = gridColumns(previousGrid);
				const lastRowStart = (Math.ceil(previousGrid.length / prevColumns) - 1) * prevColumns;
				next =
					previousGrid[Math.min(lastRowStart + (localIndex % columns), previousGrid.length - 1)];
			}
		}
		if (!next) return;
		activePortraitId = next.getAttribute('data-vael-avatar-option');
		next.focus({ preventScroll: true });
		next.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content
		onCloseAutoFocus={handleCloseAutoFocus}
		data-vael-part="profile-dialog"
		data-vael-save-scope
		class="flex max-h-[88dvh] w-full max-w-[calc(100%_-_2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-lg"
	>
		<Dialog.Header class="shrink-0 px-4 pt-4 pr-14 pb-2">
			<Dialog.Title>Profile</Dialog.Title>
			<Dialog.Description>
				Name and portrait for this local sample workspace. Saved only in this browser — there is no
				account and nothing is sent to a server.
			</Dialog.Description>
		</Dialog.Header>

		<div class="min-h-0 flex-1 space-y-5 overflow-y-auto px-4 pb-4">
			{#if controller.storageError !== null}
				<p
					role="alert"
					data-vael-part="status-alert"
					class="rounded-none bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)]"
				>
					{controller.storageError}
				</p>
			{/if}

			<div class="flex items-center gap-3">
				<LocalAvatar
					portrait={controller.portrait}
					displayName={controller.settings.displayName}
					class="size-16 shrink-0"
				/>
				<div class="min-w-0">
					<p class="truncate text-sm font-semibold">{controller.settings.displayName}</p>
					<p class="text-xs text-muted-foreground">
						{controller.hasAvatarOverride
							? `Portrait you picked: ${controller.portrait.name}`
							: `Portrait assigned to this local profile: ${controller.portrait.name}`}
					</p>
				</div>
			</div>

			<div class="space-y-2">
				<Label for="profile-display-name">Display name</Label>
				<div class="flex flex-wrap items-center gap-2">
					<Input
						id="profile-display-name"
						bind:value={draftName}
						maxlength={MAX_DISPLAY_NAME_LENGTH}
						autocomplete="off"
						class="h-11 min-h-11 min-w-40 flex-1"
					/>
					<Button
						class="min-h-11"
						data-vael-save-action
						disabled={!nameChanged || draftName.trim() === ''}
						onclick={saveName}
					>
						Save name
					</Button>
				</div>
				<p class="text-xs text-muted-foreground">
					Portrait choices apply straight away. The name applies when you save it.
				</p>
			</div>

			<div class="space-y-2">
				<p id="profile-portrait-label" class="text-sm leading-none font-medium">Portrait</p>
				<div
					role="group"
					aria-labelledby="profile-portrait-label"
					data-vael-portrait-groups
					class="space-y-4"
				>
					{#each portraitGroups as group (group.category)}
						<div role="group" aria-labelledby={groupLabelId(group.category)} class="space-y-2">
							<p
								id={groupLabelId(group.category)}
								class="text-xs font-semibold text-muted-foreground"
							>
								{group.category}
							</p>
							<div class="grid grid-cols-4 gap-1.5 min-[420px]:grid-cols-6" data-vael-portrait-grid>
								{#each group.portraits as portrait (portrait.id)}
									{@const selected = portrait.id === controller.portrait.id}
									<Button
										type="button"
										variant="ghost"
										data-vael-avatar-option={portrait.id}
										tabindex={portrait.id === activePortrait ? 0 : -1}
										onfocus={() => {
											activePortraitId = portrait.id;
										}}
										onkeydown={handlePortraitKeydown}
										aria-pressed={selected}
										aria-label={selected
											? `Use portrait ${portrait.name} (current)`
											: `Use portrait ${portrait.name}`}
										class="relative aspect-square min-h-11 min-w-11 p-1 {selected
											? 'ring-2 ring-ring'
											: ''}"
										onclick={() => controller.setAvatarOverride(portrait.id)}
									>
										<LocalAvatar
											{portrait}
											displayName={controller.settings.displayName}
											class="size-11"
										/>
										{#if selected}
											<Check
												aria-hidden="true"
												class="absolute top-0.5 right-0.5 size-3.5 rounded-full bg-background"
											/>
										{/if}
									</Button>
								{/each}
							</div>
						</div>
					{/each}
				</div>
				<div class="flex flex-wrap items-center gap-2">
					<Button
						type="button"
						variant="outline"
						class="min-h-11"
						disabled={!controller.hasAvatarOverride}
						onclick={() => controller.clearAvatarOverride()}
					>
						Reset to assigned portrait
					</Button>
					<p class="text-xs text-muted-foreground">
						Reset goes back to the portrait assigned to this local profile.
					</p>
				</div>
			</div>

			<p class="text-xs text-muted-foreground">
				Portraits are original artwork created for this sample; see
				<span class="font-mono">avatars-party-v1/NOTICE.txt</span>. A portrait saved with an earlier
				portrait pack now shows its successor portrait.
			</p>
		</div>
	</Dialog.Content>
</Dialog.Root>
