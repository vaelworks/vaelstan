<script lang="ts">
	import { Tabs as TabsPrimitive } from 'bits-ui';
	import { cn } from '#lib/utils.js';

	let {
		ref = $bindable(null),
		indicator = 'default',
		class: className,
		...restProps
	}: TabsPrimitive.TriggerProps & {
		/**
		 * Active indication for this trigger. `default` draws the one
		 * standard rule (below); `none` draws no rule, shadow, or
		 * selected fill, for tab bars that render their own indicator
		 * (the measured sliding span in `animated-tabs.svelte` — its
		 * underline is that span only, and its pill is that span only).
		 */
		indicator?: 'default' | 'none';
	} = $props();
</script>

<TabsPrimitive.Trigger
	bind:ref
	data-slot="tabs-trigger"
	data-vael-tab-indicator={indicator === 'none' ? 'none' : undefined}
	class={cn(
		"relative inline-flex h-[calc(100%_-_1px)] flex-1 items-center justify-center gap-1.5 rounded-none border border-transparent px-1.5 py-0.5 text-sm font-medium whitespace-nowrap text-[var(--vael-text-secondary)] transition-all group-data-[orientation=vertical]/tabs:w-full group-data-[orientation=vertical]/tabs:justify-start hover:text-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-1 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50 has-data-[icon=inline-end]:pr-1 has-data-[icon=inline-start]:pl-1 dark:hover:text-foreground [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
		'group-data-[variant=line]/tabs-list:bg-transparent group-data-[variant=line]/tabs-list:aria-selected:bg-transparent dark:group-data-[variant=line]/tabs-list:aria-selected:border-transparent dark:group-data-[variant=line]/tabs-list:aria-selected:bg-transparent',
		// Selected state keyed on aria-selected, the attribute Bits
		// actually renders (`data-active:` utilities never match: Bits
		// sets data-state/aria-selected, not a data-active attribute).
		// Orientation likewise keys on Bits' rendered
		// `data-orientation` attribute (`group-data-horizontal/` would
		// match nothing: Bits never renders `data-horizontal`).
		// Inactive labels use --vael-text-secondary at full opacity
		// (≥4.5:1 on every Astra surface), never an opacity blend. The
		// selected label is primary text at weight 600; the single
		// indicator is the square-ended ::after rule below — no inset
		// shadow (its curved ends read as a second curved border).
		indicator === 'none'
			? 'aria-selected:font-semibold aria-selected:text-[var(--vael-text-primary)]'
			: 'aria-selected:bg-background aria-selected:font-semibold aria-selected:text-[var(--vael-text-primary)] group-data-[orientation=horizontal]/tabs:aria-selected:rounded-b-none dark:aria-selected:bg-background dark:aria-selected:text-[var(--vael-text-primary)]',
		// Exactly one indicator: a straight, solid, square-ended 2px
		// rule flush with the trigger's bottom edge (horizontal) or
		// right edge (vertical, line variant only, as before). The
		// selected trigger's bottom corners are squared above so the
		// rule's ends are flush, never curved. Forced colors swap the
		// token fill for Highlight so the rule survives forced-colors washout.
		indicator === 'none'
			? ''
			: 'after:absolute after:rounded-none after:bg-[var(--vael-accent-text)] after:opacity-0 after:transition-opacity group-data-[orientation=horizontal]/tabs:after:inset-x-0 group-data-[orientation=horizontal]/tabs:after:bottom-0 group-data-[orientation=horizontal]/tabs:after:h-0.5 group-data-[orientation=vertical]/tabs:after:inset-y-0 group-data-[orientation=vertical]/tabs:after:-right-1 group-data-[orientation=vertical]/tabs:after:w-0.5 group-data-[orientation=horizontal]/tabs:aria-selected:after:opacity-100 group-data-[variant=line]/tabs-list:group-data-[orientation=vertical]/tabs:aria-selected:after:opacity-100 forced-colors:after:bg-[Highlight]',
		className
	)}
	{...restProps}
/>
