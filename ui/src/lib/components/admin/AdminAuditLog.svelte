<script lang="ts">
	import { auditActions, filterAuditEntries, type AdminAuditEntry } from '#lib/admin.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as Table from '#lib/components/ui/table/index.js';

	interface Props {
		/** Recorded audit entries, oldest first. */
		entries: AdminAuditEntry[];
	}

	let { entries }: Props = $props();

	let query = $state('');
	let actionFilter = $state('all');

	// Newest first: the most recent admin action is the first row, while
	// the underlying log stays in chronological (append) order.
	const displayed = $derived(
		filterAuditEntries(entries, { query, action: actionFilter }).toReversed()
	);
	const actions = $derived(auditActions(entries));
	const actionFilterLabel = $derived(actionFilter === 'all' ? 'All actions' : actionFilter);

	function formatTimestamp(iso: string): string {
		const date = new Date(iso);
		return Number.isNaN(date.getTime()) ? iso : date.toLocaleString();
	}
</script>

<div class="space-y-4">
	<div class="flex flex-wrap items-end gap-3">
		<div class="min-w-48 flex-1 space-y-1.5">
			<Label for="admin-audit-search">Search audit log</Label>
			<Input
				id="admin-audit-search"
				bind:value={query}
				class="h-11 min-h-11"
				placeholder="Actor, action, target, or outcome"
			/>
		</div>
		<div class="space-y-1.5">
			<Label for="admin-audit-action-filter">Action</Label>
			<Select.Root type="single" bind:value={actionFilter}>
				<Select.Trigger
					id="admin-audit-action-filter"
					class="h-11 min-h-11 w-52"
					aria-label="Filter audit by action: {actionFilterLabel}"
				>
					<span class="truncate">{actionFilterLabel}</span>
				</Select.Trigger>
				<Select.Content>
					<Select.Item value="all" label="All actions" class="min-h-11">All actions</Select.Item>
					{#each actions as action (action)}
						<Select.Item value={action} label={action} class="min-h-11">{action}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</div>
	</div>

	{#if displayed.length === 0}
		<p class="text-sm text-muted-foreground" role="status">
			No audit entries match. Invites, role changes, status toggles, and policy saves appear here
			automatically.
		</p>
	{:else}
		<Table.Root>
			<Table.Header>
				<Table.Row>
					<Table.Head>Timestamp</Table.Head>
					<Table.Head>Actor</Table.Head>
					<Table.Head>Action</Table.Head>
					<Table.Head>Target</Table.Head>
					<Table.Head>Outcome</Table.Head>
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#each displayed as entry (entry.id)}
					<Table.Row>
						<Table.Cell>
							<time datetime={entry.timestamp}>{formatTimestamp(entry.timestamp)}</time>
						</Table.Cell>
						<Table.Cell>{entry.actor}</Table.Cell>
						<Table.Cell class="font-mono text-xs">{entry.action}</Table.Cell>
						<Table.Cell>{entry.target}</Table.Cell>
						<Table.Cell>
							<Badge variant="secondary">{entry.outcome}</Badge>
						</Table.Cell>
					</Table.Row>
				{/each}
			</Table.Body>
		</Table.Root>
	{/if}
</div>
