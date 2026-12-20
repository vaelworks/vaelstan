<script lang="ts">
	import { Tabs, TabsContent, TabsList, TabsTrigger } from '#lib/components/ui/tabs/index.js';

	let { variant = 'line' }: { variant?: 'default' | 'line' } = $props();
	let value = $state('overview');
</script>

<div class="w-full max-w-md">
	<Tabs bind:value>
		<TabsList {variant} class="w-full justify-start">
			<TabsTrigger value="overview">Overview</TabsTrigger>
			<TabsTrigger value="details">Details</TabsTrigger>
			<TabsTrigger value="settings">Settings</TabsTrigger>
		</TabsList>
		<TabsContent value="overview" class="pt-3">
			<p class="text-sm text-muted-foreground">Overview panel content.</p>
		</TabsContent>
		<TabsContent value="details" class="pt-3">
			<p class="text-sm text-muted-foreground">Details panel content.</p>
		</TabsContent>
		<TabsContent value="settings" class="pt-3">
			<p class="text-sm text-muted-foreground">Settings panel content.</p>
		</TabsContent>
	</Tabs>
</div>
