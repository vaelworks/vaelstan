<script lang="ts">
	import { capability, type BackendMode } from '#lib/capability.js';
	import { APP_SHELL_CONTEXT, type AppShellContext } from '#lib/shell-context.js';
	import { THEME_OPTIONS } from '#lib/theme.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import { Activity, ScrollText, ShieldCheck, Users } from '@lucide/svelte';
	import { getContext } from 'svelte';

	interface Props {
		/** Demo users, for the operational summary counts. */
		users: import('#lib/admin.js').AdminUser[];
		/** Number of recorded audit entries. */
		auditCount: number;
		/** Browser-storage problem override (tests); defaults to healthy. */
		storageProblem?: boolean;
		/** Backend mode override (tests); defaults to shell/capability. */
		mode?: BackendMode;
	}

	let { users, auditCount, storageProblem = false, mode: modeProp }: Props = $props();

	const shell = getContext<AppShellContext | undefined>(APP_SHELL_CONTEXT);
	// svelte-ignore state_referenced_locally
	const mode: BackendMode = modeProp ?? shell?.mode ?? capability.mode;

	const activeUsers = $derived(users.filter((user) => user.status === 'Active').length);
	const adminUsers = $derived(users.filter((user) => user.role === 'Admin').length);
	const themeCount = $derived(THEME_OPTIONS.filter((option) => option.value !== 'system').length);

	const summary = $derived([
		{ label: 'Total users', value: String(users.length), detail: 'Demo accounts in local state' },
		{ label: 'Active users', value: String(activeUsers), detail: 'Not suspended' },
		{ label: 'Administrators', value: String(adminUsers), detail: 'Hold the Admin role locally' },
		{ label: 'Audit entries', value: String(auditCount), detail: 'Recorded admin actions' }
	]);

	const services = $derived([
		{
			name: 'Theme Registry',
			status: 'Operational',
			detail: `${themeCount} shared themes plus System, from the generated registry`,
			href: '/appearance',
			linkLabel: 'Open Appearance'
		},
		{
			name: 'Server API',
			status: mode === 'server' ? 'Operational' : 'Local demo',
			detail:
				mode === 'server'
					? 'Same-origin local server build; chat and logs stay on this machine'
					: 'Static preview build: no backend requests are made',
			href: '/chat',
			linkLabel: 'Open Chat'
		},
		{
			name: 'Local Store',
			status: storageProblem ? 'Needs attention' : 'Operational',
			detail: storageProblem
				? 'Browser storage reported a problem; this tab keeps its changes'
				: 'Admin demo state persists in this browser only',
			href: '/logs',
			linkLabel: 'Open Logs'
		},
		{
			name: 'Diagnostics Dock',
			status: 'Operational',
			detail: 'Header dock over any route, beside the full Diagnostics page',
			href: '/diagnostics',
			linkLabel: 'Open Diagnostics'
		}
	]);
</script>

<div class="space-y-6">
	<div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
		{#each summary as item (item.label)}
			<Card.Root class="rounded-none">
				<Card.Header>
					<Card.Title class="text-sm font-medium">{item.label}</Card.Title>
					<Card.Description>{item.detail}</Card.Description>
				</Card.Header>
				<Card.Content>
					<p class="text-2xl font-semibold tabular-nums">{item.value}</p>
				</Card.Content>
			</Card.Root>
		{/each}
	</div>

	<Card.Root class="rounded-none">
		<Card.Header>
			<Card.Title>Service health</Card.Title>
			<Card.Description>
				Local demo status only — nothing here probes a real server.
			</Card.Description>
		</Card.Header>
		<Card.Content class="space-y-4">
			<Table.Root>
				<Table.Header>
					<Table.Row>
						<Table.Head>Service</Table.Head>
						<Table.Head>Status</Table.Head>
						<Table.Head>Detail</Table.Head>
						<Table.Head><span class="sr-only">Quick link</span></Table.Head>
					</Table.Row>
				</Table.Header>
				<Table.Body>
					{#each services as service (service.name)}
						<Table.Row>
							<Table.Cell class="font-medium">{service.name}</Table.Cell>
							<Table.Cell>
								<Badge variant={service.status === 'Operational' ? 'secondary' : 'outline'}>
									{service.status}
								</Badge>
							</Table.Cell>
							<Table.Cell class="text-muted-foreground">{service.detail}</Table.Cell>
							<Table.Cell>
								<Button
									variant="ghost"
									size="sm"
									href={service.href}
									class="min-h-11 px-2"
									aria-label={service.linkLabel}
								>
									{service.linkLabel}
								</Button>
							</Table.Cell>
						</Table.Row>
					{/each}
				</Table.Body>
			</Table.Root>

			<div class="flex flex-wrap items-center gap-2">
				<Button variant="secondary" href="/logs" class="min-h-11 gap-2">
					<ScrollText aria-hidden="true" />
					Open Logs
				</Button>
				<Button variant="secondary" href="/diagnostics" class="min-h-11 gap-2">
					<Activity aria-hidden="true" />
					Open Diagnostics
				</Button>
				<span class="inline-flex items-center gap-1 text-sm text-muted-foreground">
					<ShieldCheck aria-hidden="true" class="size-4" />
					<Users aria-hidden="true" class="size-4" />
					Local demo state — no real authentication or server authorization.
				</span>
			</div>
		</Card.Content>
	</Card.Root>
</div>
