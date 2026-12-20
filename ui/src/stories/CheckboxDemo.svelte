<script lang="ts">
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	let {
		checked = false,
		disabled = false,
		indeterminate = false
	}: { checked?: boolean; disabled?: boolean; indeterminate?: boolean } = $props();
</script>

<div class="flex items-center gap-2">
	<Checkbox id="storybook-checkbox" bind:checked bind:indeterminate {disabled} />
	<Label for="storybook-checkbox">Accept terms</Label>
</div>
