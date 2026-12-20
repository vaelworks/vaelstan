<script lang="ts">
	import { Badge, type BadgeVariant } from '#lib/components/ui/badge/index.js';

	let { variant = 'default', label = 'Badge' }: { variant?: BadgeVariant; label?: string } =
		$props();
</script>

<Badge {variant}>{label}</Badge>
