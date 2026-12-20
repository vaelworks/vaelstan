<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	const DEFAULTS = { name: '', email: '', quantity: '1' } as const;

	let name = $state(DEFAULTS.name);
	let email = $state(DEFAULTS.email);
	let quantity = $state(DEFAULTS.quantity);
	let touched = $state<Record<string, boolean>>({});
	let submitAttempted = $state(false);
	let saved = $state<string | null>(null);

	const nameError = $derived(name.trim().length < 3 ? 'Enter at least 3 characters.' : '');
	const emailError = $derived(
		/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email.trim())
			? ''
			: 'Enter an email address like name@example.com.'
	);
	const quantityNumber = $derived(Number(quantity));
	const quantityError = $derived(
		Number.isInteger(quantityNumber) && quantityNumber >= 1 && quantityNumber <= 20
			? ''
			: 'Enter a whole number between 1 and 20.'
	);

	const fields = $derived([
		{ id: 'validation-name', label: 'Display name', error: nameError },
		{ id: 'validation-email', label: 'Email', error: emailError },
		{ id: 'validation-quantity', label: 'Copies (1–20)', error: quantityError }
	]);
	const visibleErrors = $derived(
		fields.filter((f) => f.error !== '' && (submitAttempted || touched[f.id]))
	);
	const summaryErrors = $derived(submitAttempted ? fields.filter((f) => f.error !== '') : []);
	const isValid = $derived(fields.every((f) => f.error === ''));

	function showError(id: string): string {
		const field = fields.find((f) => f.id === id);
		if (!field || field.error === '') return '';
		return submitAttempted || touched[id] ? field.error : '';
	}

	function focusField(id: string): void {
		document.getElementById(id)?.focus();
	}

	function handleSubmit(event: SubmitEvent): void {
		event.preventDefault();
		submitAttempted = true;
		saved = null;
		const firstError = fields.find((f) => f.error !== '');
		if (firstError) {
			focusField(firstError.id);
			return;
		}
		saved = `${name.trim()} · ${email.trim()} · ${quantityNumber} ${quantityNumber === 1 ? 'copy' : 'copies'}`;
	}

	function reset(): void {
		name = DEFAULTS.name;
		email = DEFAULTS.email;
		quantity = DEFAULTS.quantity;
		touched = {};
		submitAttempted = false;
		saved = null;
	}
</script>

<section aria-labelledby="validation-heading" class="space-y-6">
	<div>
		<h2 id="validation-heading" class="text-lg font-semibold">Validation</h2>
		<p class="mt-1 max-w-2xl text-sm text-muted-foreground">
			Errors appear when a field loses focus, and on submit with a linked summary that moves focus
			to the first problem. Fixing a field clears its error.
		</p>
	</div>

	{#if summaryErrors.length > 0}
		<div
			role="alert"
			class="hairline rounded-none border-[var(--vael-status-danger)] bg-[var(--vael-status-danger-tint)] px-4 py-3"
		>
			<p class="text-sm font-medium text-[var(--vael-status-danger)]">
				{summaryErrors.length === 1
					? 'One problem to fix'
					: `${summaryErrors.length} problems to fix`}
			</p>
			<ul class="mt-2 list-disc space-y-1 pl-5 text-sm">
				{#each summaryErrors as field (field.id)}
					<li>
						<button
							type="button"
							class="underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
							onclick={() => focusField(field.id)}
						>
							{field.label}: {field.error}
						</button>
					</li>
				{/each}
			</ul>
		</div>
	{/if}

	<form class="max-w-md space-y-4" data-vael-save-form onsubmit={handleSubmit} novalidate>
		<div class="space-y-1.5">
			<Label for="validation-name">Display name</Label>
			<Input
				id="validation-name"
				bind:value={name}
				placeholder="e.g. Ada Lovelace"
				autocomplete="name"
				aria-invalid={showError('validation-name') !== '' ? true : undefined}
				aria-describedby={showError('validation-name') !== ''
					? 'validation-name-error'
					: 'validation-name-hint'}
				onblur={() => (touched['validation-name'] = true)}
			/>
			{#if showError('validation-name') !== ''}
				<p id="validation-name-error" class="text-sm text-[var(--vael-status-danger)]">
					{showError('validation-name')}
				</p>
			{:else}
				<p id="validation-name-hint" class="text-xs text-muted-foreground">
					At least 3 characters.
				</p>
			{/if}
		</div>

		<div class="space-y-1.5">
			<Label for="validation-email">Email</Label>
			<Input
				id="validation-email"
				type="email"
				bind:value={email}
				placeholder="name@example.com"
				autocomplete="email"
				aria-invalid={showError('validation-email') !== '' ? true : undefined}
				aria-describedby={showError('validation-email') !== ''
					? 'validation-email-error'
					: undefined}
				onblur={() => (touched['validation-email'] = true)}
			/>
			{#if showError('validation-email') !== ''}
				<p id="validation-email-error" class="text-sm text-[var(--vael-status-danger)]">
					{showError('validation-email')}
				</p>
			{/if}
		</div>

		<div class="space-y-1.5">
			<Label for="validation-quantity">Copies (1–20)</Label>
			<Input
				id="validation-quantity"
				type="number"
				min="1"
				max="20"
				step="1"
				bind:value={quantity}
				aria-invalid={showError('validation-quantity') !== '' ? true : undefined}
				aria-describedby={showError('validation-quantity') !== ''
					? 'validation-quantity-error'
					: undefined}
				onblur={() => (touched['validation-quantity'] = true)}
			/>
			{#if showError('validation-quantity') !== ''}
				<p id="validation-quantity-error" class="text-sm text-[var(--vael-status-danger)]">
					{showError('validation-quantity')}
				</p>
			{/if}
		</div>

		<div class="flex flex-wrap items-center gap-2">
			<Button type="submit" data-vael-save-submit class="min-h-11">Check details</Button>
			<Button type="button" variant="outline" class="min-h-11" onclick={reset}>Reset</Button>
		</div>

		{#if saved !== null && isValid}
			<p role="status" class="text-sm text-[var(--vael-status-success)]">
				Looks good: {saved}. Nothing was sent anywhere — this validates locally only.
			</p>
		{/if}
		{#if visibleErrors.length > 0 && summaryErrors.length === 0}
			<p class="text-sm text-muted-foreground" role="status">
				{visibleErrors.length} field {visibleErrors.length === 1 ? 'needs' : 'need'} attention above.
			</p>
		{/if}
	</form>
</section>
