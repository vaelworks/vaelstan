<script lang="ts">
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import { cn } from '#lib/utils.js';
	import { onMount, tick, type Snippet } from 'svelte';

	/** One tab in the animated tab bar. */
	export interface AnimatedTabItem {
		value: string;
		label: string;
	}

	interface Props {
		/** Tabs to show, in order. */
		items: AnimatedTabItem[];
		/** Selected tab value. */
		value?: string;
		/** Indicator style: a sliding underline or a moving pill. */
		variant?: 'underline' | 'pill';
		/** Accessible name for the tab list. */
		'aria-label'?: string;
		/** Panel content for the selected value. */
		children?: Snippet<[{ value: string }]>;
	}

	let {
		items,
		value = $bindable(items[0]?.value ?? ''),
		variant = 'underline',
		'aria-label': ariaLabel,
		children
	}: Props = $props();

	let listEl = $state<HTMLElement | null>(null);
	let indicator = $state({ left: 0, width: 0 });

	/*
	 * Measured sliding indicator (no motion dependency): the active
	 * trigger's offset is measured after mount, on value change, and on
	 * resize; CSS transitions move it only when motion is explicitly
	 * allowed (see the style block), so keyboard focus and layout are
	 * never affected. Trigger widths are intrinsic — no layout shift.
	 */
	async function measure(): Promise<void> {
		await tick();
		if (!listEl) return;
		const active = listEl.querySelector<HTMLElement>('[data-state="active"]');
		if (!active) return;
		indicator = { left: active.offsetLeft, width: active.offsetWidth };
	}

	$effect(() => {
		void value;
		void measure();
	});

	onMount(() => {
		const resize = () => void measure();
		window.addEventListener('resize', resize);
		void measure();
		return () => window.removeEventListener('resize', resize);
	});
</script>

<!--
	Animated tabs on the shared shadcn-svelte Tabs primitive: roving
	arrow-key focus and selected state come from bits-ui unchanged; only
	the indicator position and panel entry are animated, and only when
	the personal motion setting is "allowed" and the OS allows motion.
-->
<div class="animated-tabs" data-variant={variant}>
	<Tabs.Root bind:value class="flex w-full flex-col">
		<div class="relative">
			<Tabs.List
				bind:ref={listEl}
				variant={variant === 'pill' ? 'default' : 'line'}
				aria-label={ariaLabel}
				class={cn('relative', variant === 'pill' ? 'bg-muted' : 'bg-transparent')}
			>
				{#each items as item (item.value)}
					<!-- indicator="none": the measured span below is the only
					     indicator (sliding underline, or sliding pill). -->
					<Tabs.Trigger value={item.value} indicator="none" class="relative z-10">
						{item.label}
					</Tabs.Trigger>
				{/each}
			</Tabs.List>
			<span
				aria-hidden="true"
				data-vael-part="tab-indicator"
				class={cn(
					'pointer-events-none absolute z-0',
					variant === 'underline'
						? 'bottom-0 h-0.5 bg-primary'
						: 'top-1/2 h-8 rounded-none bg-background shadow-sm'
				)}
				style="left:0;width:{indicator.width}px;transform:translateX({indicator.left}px){variant ===
				'pill'
					? ' translateY(-50%)'
					: ''}"
			></span>
		</div>
		{#each items as item (item.value)}
			<Tabs.Content value={item.value} tabindex={-1} class="pt-3">
				{#key value}
					<div class="tab-panel-enter">
						{#if value === item.value}
							{@render children?.({ value: item.value })}
						{/if}
					</div>
				{/key}
			</Tabs.Content>
		{/each}
	</Tabs.Root>
</div>

<style>
	/*
	 * Motion is opt-in twice over: the personal motion setting must be
	 * explicitly "allowed" (data-vael-motion) and the OS must allow it.
	 * With either off, the indicator jumps without transition and panels
	 * render statically. Default/system settings never animate.
	 */
	@media (prefers-reduced-motion: no-preference) {
		:global(:root[data-vael-motion='allowed']) .animated-tabs [data-vael-part='tab-indicator'] {
			transition:
				transform 280ms cubic-bezier(0.22, 1, 0.36, 1),
				width 280ms cubic-bezier(0.22, 1, 0.36, 1);
		}
		:global(:root[data-vael-motion='allowed']) .animated-tabs .tab-panel-enter {
			animation: tab-panel-in 240ms cubic-bezier(0.22, 1, 0.36, 1);
		}
	}
	@keyframes tab-panel-in {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
		to {
			opacity: 1;
			transform: translateY(0);
		}
	}
</style>
