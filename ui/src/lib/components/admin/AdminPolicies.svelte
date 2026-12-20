<script lang="ts">
	import { DEFAULT_ADMIN_POLICIES, validateAdminPolicies, type AdminPolicies } from '#lib/admin.js';
	import { THEME_OPTIONS } from '#lib/theme.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';

	interface Props {
		/** Currently saved demo policies. */
		policies: AdminPolicies;
		/** Persist edited policies (records an audit entry in the parent). */
		onSave: (policies: AdminPolicies) => void;
		/** Persist the factory defaults (records an audit entry in the parent). */
		onReset: () => void;
	}

	let { policies, onSave, onReset }: Props = $props();

	const THEME_IDS: readonly string[] = THEME_OPTIONS.map((option) => option.value);

	// Draft fields capture the saved policies once; Save/Reset commit explicitly.
	// svelte-ignore state_referenced_locally
	let defaultThemeId = $state(policies.defaultThemeId);
	// svelte-ignore state_referenced_locally
	let defaultDensity = $state<string>(policies.defaultDensity);
	// svelte-ignore state_referenced_locally
	let allowExpressiveThemes = $state(policies.allowExpressiveThemes);
	// svelte-ignore state_referenced_locally
	let sessionTimeoutMinutes = $state(String(policies.sessionTimeoutMinutes));
	// svelte-ignore state_referenced_locally
	let auditRetentionDays = $state(String(policies.auditRetentionDays));
	let errors = $state<string[]>([]);
	let status = $state<string | null>(null);

	const densityLabel = $derived(defaultDensity === 'compact' ? 'Compact' : 'Comfortable');

	function draft(): AdminPolicies {
		return {
			defaultThemeId: defaultThemeId.trim(),
			defaultDensity: defaultDensity === 'compact' ? 'compact' : 'comfortable',
			allowExpressiveThemes,
			sessionTimeoutMinutes: Number(sessionTimeoutMinutes),
			auditRetentionDays: Number(auditRetentionDays)
		};
	}

	function submit(event: SubmitEvent): void {
		event.preventDefault();
		const next = draft();
		// An unparsable density select value still validates as comfortable
		// above; only the typed fields can fail here besides the theme id.
		const validationErrors = validateAdminPolicies(next, THEME_IDS);
		errors = validationErrors;
		if (validationErrors.length > 0) {
			status = null;
			return;
		}
		onSave(next);
		status = 'Saved locally. These demo defaults apply in this browser only.';
	}

	function reset(): void {
		defaultThemeId = DEFAULT_ADMIN_POLICIES.defaultThemeId;
		defaultDensity = DEFAULT_ADMIN_POLICIES.defaultDensity;
		allowExpressiveThemes = DEFAULT_ADMIN_POLICIES.allowExpressiveThemes;
		sessionTimeoutMinutes = String(DEFAULT_ADMIN_POLICIES.sessionTimeoutMinutes);
		auditRetentionDays = String(DEFAULT_ADMIN_POLICIES.auditRetentionDays);
		errors = [];
		onReset();
		status = 'Reset to defaults and saved locally.';
	}
</script>

<form onsubmit={submit} novalidate class="max-w-2xl space-y-6">
	{#if errors.length > 0}
		<div role="alert" class="space-y-1 text-sm text-[var(--vael-status-danger)]">
			{#each errors as error (error)}
				<p>{error}</p>
			{/each}
		</div>
	{/if}

	<div class="space-y-1.5">
		<Label for="admin-default-theme">Default theme ID</Label>
		<Input
			id="admin-default-theme"
			bind:value={defaultThemeId}
			class="h-11 min-h-11"
			aria-describedby="admin-default-theme-hint"
			autocomplete="off"
		/>
		<p id="admin-default-theme-hint" class="text-sm text-muted-foreground">
			A shared theme preference id such as <span class="font-mono">system</span>,
			<span class="font-mono">vercel</span>, or <span class="font-mono">winter-yuletide</span>.
		</p>
	</div>

	<div class="space-y-1.5">
		<Label for="admin-default-density">Default density</Label>
		<Select.Root type="single" bind:value={defaultDensity}>
			<Select.Trigger
				id="admin-default-density"
				class="h-11 min-h-11 w-full sm:w-64"
				aria-label="Default density: {densityLabel}"
			>
				<span class="truncate">{densityLabel}</span>
			</Select.Trigger>
			<Select.Content>
				<Select.Item value="comfortable" label="Comfortable" class="min-h-11">
					Comfortable
				</Select.Item>
				<Select.Item value="compact" label="Compact" class="min-h-11">Compact</Select.Item>
			</Select.Content>
		</Select.Root>
	</div>

	<div class="flex items-center gap-3">
		<Switch
			id="admin-allow-expressive"
			bind:checked={allowExpressiveThemes}
			aria-label="Allow expressive themes"
		/>
		<Label for="admin-allow-expressive">Allow expressive themes</Label>
	</div>

	<div class="grid gap-4 sm:grid-cols-2">
		<div class="space-y-1.5">
			<Label for="admin-session-timeout">Session timeout (minutes)</Label>
			<Input
				id="admin-session-timeout"
				type="number"
				min="1"
				max="1440"
				bind:value={sessionTimeoutMinutes}
				class="h-11 min-h-11"
			/>
		</div>
		<div class="space-y-1.5">
			<Label for="admin-audit-retention">Audit retention (days)</Label>
			<Input
				id="admin-audit-retention"
				type="number"
				min="1"
				max="3650"
				bind:value={auditRetentionDays}
				class="h-11 min-h-11"
			/>
		</div>
	</div>

	{#if status !== null}
		<p role="status" class="text-sm text-muted-foreground">{status}</p>
	{/if}

	<div class="flex flex-wrap gap-2">
		<Button type="submit" class="min-h-11">Save policies</Button>
		<Button type="button" variant="secondary" class="min-h-11" onclick={reset}>
			Reset to defaults
		</Button>
	</div>
</form>
