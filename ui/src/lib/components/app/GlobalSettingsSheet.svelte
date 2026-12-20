<script lang="ts">
	import type { AppSettingsController } from '#lib/app-settings.svelte.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';

	interface Props {
		/** Whether the global settings sheet is open. */
		open?: boolean;
		/** Shared app-wide settings state owned by the shell. */
		controller: AppSettingsController;
	}

	let { open = $bindable(false), controller }: Props = $props();
</script>

<!--
	App-wide settings for this browser, opened by the Global settings cog.
	These are deliberately separate from Personal settings (theme, editor
	palette, density, motion, portrait — in the account menu, per profile)
	and from the read-only application defaults preview. Nothing here is
	an admin setting: there is no sign-in and nothing leaves this browser.
-->
<Sheet.Root bind:open>
	<Sheet.Content
		side="right"
		data-vael-part="global-settings"
		class="w-[92vw] max-w-[400px] gap-0 p-0"
	>
		<Sheet.Header class="hairline-b shrink-0 px-4 py-3 pr-12">
			<Sheet.Title>Global settings</Sheet.Title>
			<Sheet.Description>
				App-wide preferences stored only in this browser. They apply across profiles, themes, and
				views, separate from your personal settings.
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

			<div class="flex items-start justify-between gap-4">
				<div class="min-w-0">
					<p id="global-settings-artwork-label" class="text-sm font-medium">Decorative artwork</p>
					<p class="mt-1 text-sm text-muted-foreground" id="global-settings-artwork-description">
						Theme scenes, holiday trim, header illustrations, and seasonal motion across the app.
						Data-saving and forced-color gates still apply when this is on.
					</p>
				</div>
				<Switch
					checked={controller.settings.decorativeArtwork}
					onCheckedChange={(value: boolean) => controller.setDecorativeArtwork(value)}
					aria-labelledby="global-settings-artwork-label"
					aria-describedby="global-settings-artwork-description"
				/>
			</div>

			<div class="flex items-start justify-between gap-4">
				<div class="min-w-0">
					<p id="global-settings-status-label" class="text-sm font-medium">Status bar</p>
					<p class="mt-1 text-sm text-muted-foreground" id="global-settings-status-description">
						Line and column, local mode, and save state at the bottom of the window. When hidden it
						stays available to screen readers.
					</p>
				</div>
				<Switch
					checked={controller.settings.showStatusBar}
					onCheckedChange={(value: boolean) => controller.setShowStatusBar(value)}
					aria-labelledby="global-settings-status-label"
					aria-describedby="global-settings-status-description"
				/>
			</div>

			<p class="text-sm text-muted-foreground">
				Theme, editor palette, density, and motion for your profile live in Personal settings in the
				account menu. Application defaults there are a read-only preview.
			</p>
		</div>
	</Sheet.Content>
</Sheet.Root>
