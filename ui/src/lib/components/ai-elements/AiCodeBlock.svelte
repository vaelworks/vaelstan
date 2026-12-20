<script lang="ts">
	import type { CodeExcerpt } from '#lib/components/ai-elements/engine.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Check, Copy } from '@lucide/svelte';
	import { onDestroy } from 'svelte';

	interface Props {
		/** Exact excerpt copied from a bundled sample file. */
		code: CodeExcerpt;
	}

	let { code }: Props = $props();

	let copied = $state(false);
	let copyFailed = $state(false);
	let copiedTimer: ReturnType<typeof setTimeout> | null = null;

	onDestroy(() => {
		if (copiedTimer !== null) clearTimeout(copiedTimer);
	});

	/** Copy the excerpt; failures surface inline with a retry, never silently. */
	async function copyCode(): Promise<void> {
		try {
			if (!navigator.clipboard?.writeText) throw new Error('clipboard unavailable');
			await navigator.clipboard.writeText(code.code);
		} catch {
			copyFailed = true;
			copied = false;
			return;
		}
		copyFailed = false;
		copied = true;
		if (copiedTimer !== null) clearTimeout(copiedTimer);
		copiedTimer = setTimeout(() => {
			copied = false;
			copiedTimer = null;
		}, 2000);
	}
</script>

<figure
	data-vael-part="ai-code"
	class="overflow-hidden rounded-none border border-[var(--vael-border-default)]"
>
	<figcaption
		class="flex min-h-11 items-center gap-2 border-b border-[var(--vael-border-subtle)] bg-[var(--vael-bg-sunken)] px-3 py-1"
	>
		<span class="min-w-0 truncate font-mono text-xs">
			{code.path}:{code.startLine}–{code.endLine}
			<span class="sr-only">({code.language})</span>
		</span>
		<span aria-hidden="true" class="text-xs text-muted-foreground">{code.language}</span>
		<Button
			size="sm"
			variant="ghost"
			class="ml-auto h-11 min-h-11 shrink-0 px-2"
			onclick={() => void copyCode()}
			aria-label={`Copy code from ${code.path} lines ${code.startLine} to ${code.endLine}`}
		>
			{#if copied}
				<Check />
				Copied
			{:else if copyFailed}
				<Copy />
				Retry copy
			{:else}
				<Copy />
				Copy
			{/if}
		</Button>
	</figcaption>
	<pre
		class="overflow-x-auto bg-[var(--vael-bg-sunken)] px-3 py-2 font-mono text-[12.5px] leading-5 text-[var(--vael-text-primary)] select-text">{code.code}</pre>
	{#if copyFailed}
		<p
			role="alert"
			class="border-t border-[var(--vael-border-subtle)] px-3 py-2 text-xs text-muted-foreground"
		>
			The code could not be copied in this browser. Select the text above to copy it manually.
		</p>
	{/if}
</figure>
