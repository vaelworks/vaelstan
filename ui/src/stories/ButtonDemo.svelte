<script lang="ts">
	import { Button, type ButtonSize, type ButtonVariant } from '#lib/components/ui/button/index.js';

	let {
		variant = 'default',
		size = 'default',
		disabled = false,
		label = 'Button'
	}: {
		variant?: ButtonVariant;
		size?: ButtonSize;
		disabled?: boolean;
		label?: string;
	} = $props();
</script>

<Button {variant} {size} {disabled}>{label}</Button>
