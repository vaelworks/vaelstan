<script lang="ts">
	import type { PersonalSettingsController } from '#lib/account/controller.svelte.js';
	import ThemePicker from '#lib/components/workspace/ThemePicker.svelte';
	import EditorPalettePicker from '#lib/components/workspace/EditorPalettePicker.svelte';
	import EditorPaletteSample from '#lib/components/workspace/EditorPaletteSample.svelte';
	import * as RadioGroup from '#lib/components/ui/radio-group/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import {
		DENSITY_OPTIONS,
		MOTION_OPTIONS,
		type DensityPreference,
		type MotionPreference
	} from '#lib/account/settings.js';
	import { themeOption } from '#lib/theme.js';
	import {
		editorPaletteOption,
		editorSampleTokens,
		type EditorPalette,
		type EditorPaletteOverrideReason
	} from '#lib/editor/theme.js';

	interface Props {
		/** Whether the settings sheet is open. */
		open?: boolean;
		/** Shared personal-settings state owned by the page. */
		controller: PersonalSettingsController;
		/** Current theme preference, edited through the appearance picker. */
		themeValue?: string;
		/** Called when the appearance picker chooses a theme. */
		onThemeChange?: (value: string) => void;
		/** Current editor palette preference (`follow` or a palette id). */
		editorPaletteValue?: string;
		/** Called when the editor palette picker chooses a palette. */
		onEditorPaletteChange?: (value: string) => void;
		/** Palette the editor actually renders now, or null when following the app colours. */
		editorPaletteEffective?: EditorPalette | null;
		/** Why a chosen palette is overridden, or null when none is. */
		editorPaletteForcedReason?: EditorPaletteOverrideReason | null;
		/**
		 * CSS selector for the element to focus on close instead of the (possibly removed)
		 * element that opened the sheet — e.g. the persistent account
		 * trigger when opened from a menu item or the command palette.
		 */
		closeFocusSelector?: string;
	}

	let {
		open = $bindable(false),
		controller,
		themeValue = 'system',
		onThemeChange,
		editorPaletteValue = 'follow',
		onEditorPaletteChange,
		editorPaletteEffective = null,
		editorPaletteForcedReason = null,
		closeFocusSelector
	}: Props = $props();

	/** Return focus to `closeFocusSelector` on close when the caller named one. */
	function handleCloseAutoFocus(event: Event): void {
		if (!closeFocusSelector) return;
		event.preventDefault();
		document.querySelector<HTMLElement>(closeFocusSelector)?.focus();
	}
</script>

<Sheet.Root bind:open>
	<Sheet.Content
		onCloseAutoFocus={handleCloseAutoFocus}
		side="right"
		data-vael-part="personal-settings"
		class="w-[92vw] max-w-[400px] gap-0 p-0"
	>
		<Sheet.Header class="hairline-b shrink-0 px-4 py-3 pr-12">
			<Sheet.Title>Personal settings</Sheet.Title>
			<Sheet.Description>
				Theme, editor palette, density, and motion for this local profile. Stored only in this
				browser; changes apply at once and keep your editor and chat drafts untouched.
			</Sheet.Description>
		</Sheet.Header>

		<div class="min-h-0 flex-1 space-y-6 overflow-y-auto px-4 py-4">
			{#if controller.storageError !== null}
				<p
					role="alert"
					data-vael-part="status-alert"
					class="rounded-none bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)]"
				>
					{controller.storageError}
				</p>
			{/if}

			<section aria-labelledby="personal-settings-appearance" class="space-y-2">
				<h3 id="personal-settings-appearance" class="text-sm font-semibold">Theme</h3>
				<p class="text-sm text-muted-foreground">
					Whole theme: <span class="font-medium text-foreground">
						{themeOption(themeValue).label}
					</span>
				</p>
				<ThemePicker value={themeValue} onChange={onThemeChange} />
				<p class="text-xs text-muted-foreground">
					One choice owns colour, structure, and artwork. System follows your device colour scheme.
				</p>
			</section>

			<section aria-labelledby="personal-settings-editor-palette" class="space-y-2">
				<h3 id="personal-settings-editor-palette" class="text-sm font-semibold">Editor palette</h3>
				<p class="text-sm text-muted-foreground">
					Palette: <span class="font-medium text-foreground">
						{editorPaletteOption(editorPaletteValue).label}
					</span>
				</p>
				<EditorPalettePicker
					value={editorPaletteValue}
					onChange={onEditorPaletteChange}
					forcedReason={editorPaletteForcedReason}
				/>
				<EditorPaletteSample tokens={editorSampleTokens(editorPaletteEffective)} />
				{#if editorPaletteForcedReason}
					<p class="text-xs text-muted-foreground">
						{editorPaletteForcedReason === 'forced-colors'
							? 'Forced colours are in use, so the editor follows the application colours. Your choice is kept.'
							: 'A high-contrast app theme is in use, so the editor follows the application colours. Your choice is kept.'}
					</p>
				{:else}
					<p class="text-xs text-muted-foreground">
						Syntax colours only, for both editor engines. Independent of the whole theme above;
						drafts, caret, selection, and undo are kept.
					</p>
				{/if}
			</section>

			<section aria-labelledby="personal-settings-density" class="space-y-2">
				<h3 id="personal-settings-density" class="text-sm font-semibold">Density</h3>
				<RadioGroup.Root
					aria-labelledby="personal-settings-density"
					value={controller.settings.density}
					onValueChange={(value: string) => controller.setDensity(value as DensityPreference)}
					class="gap-1"
				>
					{#each DENSITY_OPTIONS as option (option.value)}
						<div class="flex min-h-11 items-center gap-3">
							<RadioGroup.Item
								id="density-{option.value}"
								value={option.value}
								aria-label={option.label}
								class="size-5 shrink-0"
							/>
							<label for="density-{option.value}" class="min-h-11 flex-1 content-center text-sm">
								{option.label}
							</label>
						</div>
					{/each}
				</RadioGroup.Root>
				<p class="text-xs text-muted-foreground">
					Compact tightens spacing on fine pointers. Touch targets stay at least 44px.
				</p>
			</section>

			<section aria-labelledby="personal-settings-motion" class="space-y-2">
				<h3 id="personal-settings-motion" class="text-sm font-semibold">Motion</h3>
				<RadioGroup.Root
					aria-labelledby="personal-settings-motion"
					value={controller.settings.motion}
					onValueChange={(value: string) => controller.setMotion(value as MotionPreference)}
					class="gap-1"
				>
					{#each MOTION_OPTIONS as option (option.value)}
						<div class="flex min-h-11 items-center gap-3">
							<RadioGroup.Item
								id="motion-{option.value}"
								value={option.value}
								aria-label={option.label}
								class="size-5 shrink-0"
							/>
							<label for="motion-{option.value}" class="min-h-11 flex-1 content-center text-sm">
								{option.label}
							</label>
						</div>
					{/each}
				</RadioGroup.Root>
				<p class="text-xs text-muted-foreground">
					Reduced turns animation off here. Allow motion still respects your system reduced-motion
					setting.
				</p>
			</section>
		</div>
	</Sheet.Content>
</Sheet.Root>
