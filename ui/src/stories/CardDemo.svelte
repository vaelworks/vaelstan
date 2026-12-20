<script lang="ts">
	import {
		Card,
		CardAction,
		CardContent,
		CardDescription,
		CardFooter,
		CardHeader,
		CardTitle
	} from '#lib/components/ui/card/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
</script>

<Card class="w-full max-w-md">
	<CardHeader>
		<CardTitle>Card title</CardTitle>
		<CardDescription>Card description on the shared surface token.</CardDescription>
		<CardAction><Badge variant="secondary">New</Badge></CardAction>
	</CardHeader>
	<CardContent>
		<p class="text-sm text-muted-foreground">
			Card content sits on the card surface with the standard straight borders.
		</p>
	</CardContent>
	<CardFooter class="justify-end gap-2">
		<Button variant="ghost" size="sm">Cancel</Button>
		<Button size="sm">Save</Button>
	</CardFooter>
</Card>
