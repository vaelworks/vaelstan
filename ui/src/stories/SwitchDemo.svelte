<script lang="ts">
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	let {
		checked = false,
		disabled = false,
		size = 'default'
	}: { checked?: boolean; disabled?: boolean; size?: 'sm' | 'default' } = $props();
</script>

<div class="flex items-center gap-2">
	<Switch id="storybook-switch" bind:checked {disabled} {size} />
	<Label for="storybook-switch">Notifications</Label>
</div>
