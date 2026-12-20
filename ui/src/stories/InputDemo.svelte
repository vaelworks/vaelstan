<script lang="ts">
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	let {
		placeholder = 'Enter text',
		disabled = false,
		invalid = false,
		value = '',
		label = 'Name'
	}: {
		placeholder?: string;
		disabled?: boolean;
		invalid?: boolean;
		value?: string;
		label?: string;
	} = $props();
</script>

<div class="grid w-64 gap-2">
	<Label for="storybook-input">{label}</Label>
	<Input
		id="storybook-input"
		bind:value
		{placeholder}
		{disabled}
		aria-invalid={invalid || undefined}
	/>
	{#if invalid}
		<p class="text-sm text-destructive">Enter a valid value.</p>
	{/if}
</div>
