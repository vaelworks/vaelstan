<script lang="ts">
	import AdminAuditLog from './AdminAuditLog.svelte';
	import AdminOverview from './AdminOverview.svelte';
	import AdminPoliciesTab from './AdminPolicies.svelte';
	import AdminUsers from './AdminUsers.svelte';
	import {
		DEFAULT_ADMIN_POLICIES,
		appendAuditEntry,
		loadAdminState,
		makeAuditEntry,
		nextAdminUserId,
		saveAdminState,
		type AdminPolicies,
		type AdminRole,
		type AdminState,
		type AdminUser
	} from '#lib/admin.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';

	interface Props {
		/** Initial state override (tests); defaults to browser-local storage. */
		initialState?: AdminState;
		/** Browser-storage problem override for the health summary (tests). */
		storageProblem?: boolean;
	}

	let { initialState, storageProblem = false }: Props = $props();

	// svelte-ignore state_referenced_locally
	const loaded = initialState ?? loadAdminState().state;
	let adminState = $state<AdminState>(loaded);
	let tab = $state('overview');
	let persistError = $state<string | null>(null);

	function commit(next: AdminState): void {
		adminState = next;
		persistError = saveAdminState(next);
	}

	function inviteUser(input: { name: string; email: string; role: AdminRole }): void {
		const user: AdminUser = {
			id: nextAdminUserId(adminState.users),
			name: input.name,
			email: input.email,
			role: input.role,
			status: 'Active'
		};
		const withAudit = appendAuditEntry(
			{ ...adminState, users: [...adminState.users, user] },
			makeAuditEntry('user.invited', user.email)
		);
		commit(withAudit);
	}

	function changeRole(user: AdminUser, role: AdminRole): void {
		if (role === user.role) return;
		commit(
			appendAuditEntry(
				{
					...adminState,
					users: adminState.users.map((entry) =>
						entry.id === user.id ? { ...entry, role } : entry
					)
				},
				makeAuditEntry('user.role_changed', user.email)
			)
		);
	}

	function toggleStatus(user: AdminUser, active: boolean): void {
		const status = active ? 'Active' : 'Suspended';
		if (status === user.status) return;
		commit(
			appendAuditEntry(
				{
					...adminState,
					users: adminState.users.map((entry) =>
						entry.id === user.id ? { ...entry, status } : entry
					)
				},
				makeAuditEntry(active ? 'user.activated' : 'user.suspended', user.email)
			)
		);
	}

	function savePolicies(policies: AdminPolicies): void {
		commit(
			appendAuditEntry({ ...adminState, policies }, makeAuditEntry('policies.updated', 'policies'))
		);
	}

	function resetPolicies(): void {
		commit(
			appendAuditEntry(
				{ ...adminState, policies: { ...DEFAULT_ADMIN_POLICIES } },
				makeAuditEntry('policies.reset', 'policies')
			)
		);
	}
</script>

<div data-vael-part="admin-panel" class="min-h-0 flex-1 overflow-y-auto px-4 py-6">
	<div class="mx-auto w-full max-w-6xl space-y-6">
		<header class="space-y-2">
			<h1 class="text-xl font-semibold">Admin Panel</h1>
			<p class="max-w-3xl text-sm text-muted-foreground">
				User-facing and admin usage split for this reference app: the everyday surfaces stay under
				Editor, Logs, Diagnostics, Chat, Dashboard, Components, Layouts, and Appearance, while demo
				users, policies, and their audit log live here.
			</p>
			<div class="flex flex-wrap items-center gap-2">
				<Badge variant="outline">Local demo · no real authentication or server authorization</Badge>
				<Badge variant="secondary">Browser-local state only</Badge>
			</div>
			{#if persistError !== null}
				<p role="alert" class="text-sm text-[var(--vael-status-danger)]">{persistError}</p>
			{:else if storageProblem}
				<p role="alert" class="text-sm text-[var(--vael-status-danger)]">
					Browser storage reported a problem; this tab keeps its changes.
				</p>
			{/if}
		</header>

		<Tabs.Root bind:value={tab}>
			<Tabs.List class="flex-wrap">
				<Tabs.Trigger value="overview" class="min-h-11">Overview &amp; System Health</Tabs.Trigger>
				<Tabs.Trigger value="users" class="min-h-11">Users &amp; Roles (RBAC)</Tabs.Trigger>
				<Tabs.Trigger value="policies" class="min-h-11">Policies &amp; Defaults</Tabs.Trigger>
				<Tabs.Trigger value="audit" class="min-h-11">Audit Log</Tabs.Trigger>
			</Tabs.List>

			<Tabs.Content value="overview" class="pt-4">
				<AdminOverview
					users={adminState.users}
					auditCount={adminState.audit.length}
					{storageProblem}
				/>
			</Tabs.Content>

			<Tabs.Content value="users" class="pt-4">
				<AdminUsers
					users={adminState.users}
					onRoleChange={changeRole}
					onStatusToggle={toggleStatus}
					onInvite={inviteUser}
				/>
			</Tabs.Content>

			<Tabs.Content value="policies" class="pt-4">
				<AdminPoliciesTab
					policies={adminState.policies}
					onSave={savePolicies}
					onReset={resetPolicies}
				/>
			</Tabs.Content>

			<Tabs.Content value="audit" class="pt-4">
				<AdminAuditLog entries={adminState.audit} />
			</Tabs.Content>
		</Tabs.Root>
	</div>
</div>
