<script lang="ts">
	import type { PersonalSettingsController } from '#lib/account/controller.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { LOCAL_SAMPLE_DEFAULTS } from '#lib/account/settings.js';
	import { themeOption } from '#lib/theme.js';

	interface Props {
		/** Whether the defaults preview dialog is open. */
		open?: boolean;
		/** Shared personal-settings state, shown for comparison only. */
		controller: PersonalSettingsController;
		/** Current personal theme preference, shown for comparison only. */
		themeValue?: string;
		/**
		 * CSS selector for the element to focus on close instead of the (possibly removed)
		 * element that opened the dialog — e.g. the persistent account
		 * trigger when opened from a menu item or the command palette.
		 */
		closeFocusSelector?: string;
	}

	let {
		open = $bindable(false),
		controller,
		themeValue = 'system',
		closeFocusSelector
	}: Props = $props();

	/** Return focus to `closeFocusSelector` on close when the caller named one. */
	function handleCloseAutoFocus(event: Event): void {
		if (!closeFocusSelector) return;
		event.preventDefault();
		document.querySelector<HTMLElement>(closeFocusSelector)?.focus();
	}

	const rows = $derived([
		{
			label: 'Theme',
			sampleDefault: 'System',
			personal: themeOption(themeValue).label
		},
		{
			label: 'Density',
			sampleDefault: LOCAL_SAMPLE_DEFAULTS.density === 'compact' ? 'Compact' : 'Comfortable',
			personal: controller.settings.density === 'compact' ? 'Compact' : 'Comfortable'
		},
		{
			label: 'Motion',
			sampleDefault: 'Use system setting',
			personal:
				controller.settings.motion === 'reduced'
					? 'Reduced'
					: controller.settings.motion === 'allowed'
						? 'Allow motion'
						: 'Use system setting'
		},
		{
			label: 'Display name',
			sampleDefault: LOCAL_SAMPLE_DEFAULTS.displayName,
			personal: controller.settings.displayName
		}
	]);
</script>

<Dialog.Root bind:open>
	<Dialog.Content
		onCloseAutoFocus={handleCloseAutoFocus}
		data-vael-part="application-defaults-dialog"
		class="flex max-h-[88dvh] w-full max-w-[calc(100%_-_2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-md"
	>
		<Dialog.Header class="shrink-0 px-4 pt-4 pr-14 pb-2">
			<Dialog.Title>Application defaults — local preview</Dialog.Title>
			<Dialog.Description>
				Preview only. These are the sample defaults a new local profile starts from in this browser.
				Viewing them changes nothing for anyone else, applies nowhere else, and grants no
				administrator access or other permissions.
			</Dialog.Description>
		</Dialog.Header>

		<div class="min-h-0 flex-1 overflow-y-auto px-4 pb-4">
			<table class="w-full text-sm">
				<thead>
					<tr class="hairline-b text-left text-xs text-muted-foreground">
						<th scope="col" class="py-2 pr-2 font-medium">Setting</th>
						<th scope="col" class="px-2 py-2 font-medium">Sample default</th>
						<th scope="col" class="py-2 pl-2 font-medium">Your personal setting</th>
					</tr>
				</thead>
				<tbody>
					{#each rows as row (row.label)}
						<tr class="hairline-b last:border-b-0">
							<th scope="row" class="py-2.5 pr-2 text-left font-medium">{row.label}</th>
							<td class="px-2 py-2.5">{row.sampleDefault}</td>
							<td class="py-2.5 pl-2">{row.personal}</td>
						</tr>
					{/each}
				</tbody>
			</table>
			<p class="pt-3 text-xs text-muted-foreground">
				To change how this sample looks for you, use Personal settings in the account menu. App-wide
				artwork and status-bar preferences live in Global settings (the cog at the foot of the side
				pane). This preview is read-only, and there is no sign-in.
			</p>
		</div>

		<Dialog.Footer class="shrink-0 px-4 pb-4">
			<Button variant="outline" class="min-h-11" onclick={() => (open = false)}>Close</Button>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
