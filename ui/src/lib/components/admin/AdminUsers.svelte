<script lang="ts">
	import {
		ADMIN_ROLES,
		ADMIN_USER_STATUSES,
		filterAdminUsers,
		validateInvite,
		type AdminRole,
		type AdminUser
	} from '#lib/admin.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import { UserPlus } from '@lucide/svelte';

	interface Props {
		/** Demo users to list and edit locally. */
		users: AdminUser[];
		/** Change a user's role (records an audit entry in the parent). */
		onRoleChange: (user: AdminUser, role: AdminRole) => void;
		/** Toggle a user's status (records an audit entry in the parent). */
		onStatusToggle: (user: AdminUser, active: boolean) => void;
		/** Invite a new demo user (records an audit entry in the parent). */
		onInvite: (input: { name: string; email: string; role: AdminRole }) => void;
	}

	let { users, onRoleChange, onStatusToggle, onInvite }: Props = $props();

	let query = $state('');
	let roleFilter = $state('all');
	let statusFilter = $state('all');

	const filtered = $derived(
		filterAdminUsers(users, { query, role: roleFilter, status: statusFilter })
	);
	const roleFilterLabel = $derived(roleFilter === 'all' ? 'All roles' : roleFilter);
	const statusFilterLabel = $derived(statusFilter === 'all' ? 'All statuses' : statusFilter);

	let inviteOpen = $state(false);
	let inviteName = $state('');
	let inviteEmail = $state('');
	let inviteRole = $state<string>('Member');
	let inviteErrors = $state<string[]>([]);

	const inviteRoleLabel = $derived(inviteRole);

	function submitInvite(event: SubmitEvent): void {
		event.preventDefault();
		const input = { name: inviteName.trim(), email: inviteEmail.trim(), role: inviteRole };
		const errors = validateInvite(input, users);
		inviteErrors = errors;
		if (errors.length > 0) return;
		onInvite({ name: input.name, email: input.email, role: inviteRole as AdminRole });
		inviteName = '';
		inviteEmail = '';
		inviteRole = 'Member';
		inviteErrors = [];
		inviteOpen = false;
	}

	function changeRole(user: AdminUser, role: string): void {
		if (role === user.role) return;
		if (role === 'Admin' || role === 'Operator' || role === 'Member' || role === 'Viewer') {
			onRoleChange(user, role);
		}
	}
</script>

<div class="space-y-4">
	<div class="flex flex-wrap items-end gap-3">
		<div class="min-w-48 flex-1 space-y-1.5">
			<Label for="admin-user-search">Search users</Label>
			<Input
				id="admin-user-search"
				bind:value={query}
				class="h-11 min-h-11"
				placeholder="Name or email"
			/>
		</div>
		<div class="space-y-1.5">
			<Label for="admin-role-filter">Role</Label>
			<Select.Root type="single" bind:value={roleFilter}>
				<Select.Trigger
					id="admin-role-filter"
					class="h-11 min-h-11 w-40"
					aria-label="Filter by role: {roleFilterLabel}"
				>
					<span class="truncate">{roleFilterLabel}</span>
				</Select.Trigger>
				<Select.Content>
					<Select.Item value="all" label="All roles" class="min-h-11">All roles</Select.Item>
					{#each ADMIN_ROLES as role (role)}
						<Select.Item value={role} label={role} class="min-h-11">{role}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</div>
		<div class="space-y-1.5">
			<Label for="admin-status-filter">Status</Label>
			<Select.Root type="single" bind:value={statusFilter}>
				<Select.Trigger
					id="admin-status-filter"
					class="h-11 min-h-11 w-40"
					aria-label="Filter by status: {statusFilterLabel}"
				>
					<span class="truncate">{statusFilterLabel}</span>
				</Select.Trigger>
				<Select.Content>
					<Select.Item value="all" label="All statuses" class="min-h-11">All statuses</Select.Item>
					{#each ADMIN_USER_STATUSES as status (status)}
						<Select.Item value={status} label={status} class="min-h-11">{status}</Select.Item>
					{/each}
				</Select.Content>
			</Select.Root>
		</div>

		<Dialog.Root bind:open={inviteOpen}>
			<Dialog.Trigger>
				{#snippet child({ props })}
					<Button {...props} variant="default" class="min-h-11 gap-2">
						<UserPlus aria-hidden="true" />
						Invite user
					</Button>
				{/snippet}
			</Dialog.Trigger>
			<Dialog.Content class="rounded-none">
				<form onsubmit={submitInvite} novalidate class="space-y-4">
					<Dialog.Header>
						<Dialog.Title>Invite user</Dialog.Title>
						<Dialog.Description>
							Adds a demo user to local state only. No invitation is sent anywhere.
						</Dialog.Description>
					</Dialog.Header>

					{#if inviteErrors.length > 0}
						<div role="alert" class="space-y-1 text-sm text-[var(--vael-status-danger)]">
							{#each inviteErrors as error (error)}
								<p>{error}</p>
							{/each}
						</div>
					{/if}

					<div class="space-y-1.5">
						<Label for="invite-name">Name</Label>
						<Input id="invite-name" bind:value={inviteName} class="h-11 min-h-11" />
					</div>
					<div class="space-y-1.5">
						<Label for="invite-email">Email</Label>
						<Input
							id="invite-email"
							type="email"
							bind:value={inviteEmail}
							class="h-11 min-h-11"
							autocomplete="off"
						/>
					</div>
					<div class="space-y-1.5">
						<Label for="invite-role">Role</Label>
						<Select.Root type="single" bind:value={inviteRole}>
							<Select.Trigger
								id="invite-role"
								class="h-11 min-h-11 w-full"
								aria-label="Invite role: {inviteRoleLabel}"
							>
								<span class="truncate">{inviteRoleLabel}</span>
							</Select.Trigger>
							<Select.Content>
								{#each ADMIN_ROLES as role (role)}
									<Select.Item value={role} label={role} class="min-h-11">{role}</Select.Item>
								{/each}
							</Select.Content>
						</Select.Root>
					</div>

					<Dialog.Footer>
						<Button
							type="button"
							variant="secondary"
							class="min-h-11"
							onclick={() => (inviteOpen = false)}
						>
							Cancel
						</Button>
						<Button type="submit" class="min-h-11">Invite user</Button>
					</Dialog.Footer>
				</form>
			</Dialog.Content>
		</Dialog.Root>
	</div>

	{#if filtered.length === 0}
		<p class="text-sm text-muted-foreground" role="status">
			No demo users match this search. Clear the search or filters to see everyone.
		</p>
	{:else}
		<Table.Root>
			<Table.Header>
				<Table.Row>
					<Table.Head>Name</Table.Head>
					<Table.Head>Email</Table.Head>
					<Table.Head>Role</Table.Head>
					<Table.Head>Status</Table.Head>
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#each filtered as user (user.id)}
					<Table.Row>
						<Table.Cell class="font-medium">{user.name}</Table.Cell>
						<Table.Cell>{user.email}</Table.Cell>
						<Table.Cell>
							<Select.Root
								type="single"
								value={user.role}
								onValueChange={(value) => changeRole(user, value)}
							>
								<Select.Trigger
									class="h-11 min-h-11 w-36"
									aria-label="Role for {user.name}: {user.role}"
								>
									<span class="truncate">{user.role}</span>
								</Select.Trigger>
								<Select.Content>
									{#each ADMIN_ROLES as role (role)}
										<Select.Item value={role} label={role} class="min-h-11">{role}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						</Table.Cell>
						<Table.Cell>
							<span class="inline-flex items-center gap-2">
								<Badge variant={user.status === 'Active' ? 'secondary' : 'outline'}>
									{user.status}
								</Badge>
								<Switch
									checked={user.status === 'Active'}
									aria-label="Status for {user.name}"
									onCheckedChange={(active) => onStatusToggle(user, active)}
								/>
							</span>
						</Table.Cell>
					</Table.Row>
				{/each}
			</Table.Body>
		</Table.Root>
	{/if}
</div>
