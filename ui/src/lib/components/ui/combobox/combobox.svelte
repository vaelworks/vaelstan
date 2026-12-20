<script lang="ts">
	import { Combobox as ComboboxPrimitive } from 'bits-ui';
	import { Check, ChevronDown } from '@lucide/svelte';
	import { cn } from '#lib/utils.js';

	/** One selectable option. */
	export interface ComboboxOption {
		value: string;
		label: string;
	}

	interface Props {
		/** Selectable options; the list filters as the user types. */
		options: ComboboxOption[];
		/** Selected value. */
		value?: string;
		/** Placeholder shown in the input when nothing is selected. */
		placeholder?: string;
		/** Accessible name for the input. */
		'aria-label'?: string;
		/** Text shown when no option matches the typed search. */
		emptyText?: string;
		/** Extra classes for the combobox wrapper. */
		class?: string;
		/** Called with the new value when the selection changes. */
		onValueChange?: (value: string) => void;
		/** Called when the selected file/option is confirmed (demo wiring). */
		onSelect?: (option: ComboboxOption) => void;
	}

	let {
		options,
		value = $bindable(''),
		placeholder = 'Search…',
		'aria-label': ariaLabel,
		emptyText = 'No matches.',
		class: className,
		onValueChange,
		onSelect
	}: Props = $props();

	let searchValue = $state('');
	let open = $state(false);

	const filtered = $derived(
		searchValue.trim() === ''
			? options
			: options.filter((option) =>
					option.label.toLowerCase().includes(searchValue.trim().toLowerCase())
				)
	);
	const selectedLabel = $derived(options.find((option) => option.value === value)?.label ?? '');

	function handleValueChange(next: string | null): void {
		const nextValue = next ?? '';
		value = nextValue;
		onValueChange?.(nextValue);
		const option = options.find((entry) => entry.value === nextValue);
		if (option) onSelect?.(option);
		searchValue = '';
	}
</script>

<!--
	Single-select combobox composed on the bits-ui Combobox primitive
	(there is no registry combobox item): a labelled text input with a
	filtered listbox, arrow-key navigation, and type-to-search. Styling
	follows the shared Select trigger/content tokens.
-->
<ComboboxPrimitive.Root
	type="single"
	{open}
	bind:value
	onOpenChange={(next: boolean) => (open = next)}
	onValueChange={handleValueChange}
>
	<div class={cn('relative w-full', className)} data-slot="combobox">
		<ComboboxPrimitive.Input
			oninput={(event: Event) => (searchValue = (event.currentTarget as HTMLInputElement).value)}
			placeholder={selectedLabel && !open ? selectedLabel : placeholder}
			aria-label={ariaLabel}
			onfocus={() => (open = true)}
			class="h-9 w-full min-w-0 rounded-none border border-input bg-transparent pr-9 pl-2.5 text-base transition-colors outline-none placeholder:text-[var(--vael-placeholder-ink)] focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 md:text-sm dark:bg-input/30"
		/>
		<ComboboxPrimitive.Trigger
			class="absolute top-1/2 right-1 flex size-7 -translate-y-1/2 items-center justify-center rounded-none text-muted-foreground outline-none hover:bg-muted hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
			aria-label="Open options"
		>
			<ChevronDown class="size-4" />
		</ComboboxPrimitive.Trigger>
	</div>
	<ComboboxPrimitive.Portal>
		<ComboboxPrimitive.Content
			class="z-50 max-h-72 w-(--bits-combobox-anchor-width) min-w-36 overflow-x-hidden overflow-y-auto rounded-none border bg-popover p-1 text-popover-foreground shadow-md"
			sideOffset={4}
		>
			<ComboboxPrimitive.Viewport class="p-0">
				{#if filtered.length === 0}
					<p class="px-2 py-2 text-sm text-muted-foreground" role="status">{emptyText}</p>
				{:else}
					{#each filtered as option (option.value)}
						<ComboboxPrimitive.Item
							value={option.value}
							label={option.label}
							class="relative flex cursor-default items-center gap-2 rounded-none px-2 py-1.5 text-sm outline-none select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground data-selected:bg-accent data-selected:text-accent-foreground"
						>
							{#snippet children({ selected })}
								<Check class={cn('size-4 shrink-0', selected ? 'opacity-100' : 'opacity-0')} />
								<span class="truncate">{option.label}</span>
							{/snippet}
						</ComboboxPrimitive.Item>
					{/each}
				{/if}
			</ComboboxPrimitive.Viewport>
		</ComboboxPrimitive.Content>
	</ComboboxPrimitive.Portal>
</ComboboxPrimitive.Root>
