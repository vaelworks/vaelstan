<script lang="ts">
	import ComponentPageHeader from '#lib/components/component-pages/ComponentPageHeader.svelte';
	import AiMessage from '#lib/components/ai-elements/AiMessage.svelte';
	import WorkspaceFileTree from '#lib/components/workspace/WorkspaceFileTree.svelte';
	import { MAX_PROMPT_CHARS, EXAMPLE_PROMPTS } from '#lib/components/ai-elements/engine.js';
	import {
		AiElementsController,
		type AiMessage as AiMessageType
	} from '#lib/components/ai-elements/controller.svelte.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { SAMPLE_FILES } from '#lib/workspace/files.js';
	import { Files, SendHorizontal, Square, Trash2, X } from '@lucide/svelte';
	import { onDestroy, onMount, tick } from 'svelte';

	interface Props {
		/** Conversation state override (tests); a local one is created otherwise. */
		controller?: AiElementsController;
	}

	let { controller: controllerProp }: Props = $props();

	// svelte-ignore state_referenced_locally
	const controller = controllerProp ?? new AiElementsController();

	let draft = $state('');
	/** Bundled file shown in the tree preview panel (local only). */
	let previewPath = $state<string | null>(null);
	/** Narrow-screen bundled-files sheet (the aside is desktop-only). */
	let filesSheetOpen = $state(false);
	let editingEarlier = $state(false);
	let clearOpen = $state(false);
	let composerElement = $state<HTMLTextAreaElement | null>(null);
	let scrollerElement = $state<HTMLDivElement | null>(null);
	let stickToBottom = $state(true);
	let reducedMotion = $state(false);

	onMount(() => {
		try {
			reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
		} catch {
			reducedMotion = false;
		}
		composerElement?.focus();
	});

	onDestroy(() => {
		controller.dispose();
	});

	const lastAssistantId = $derived(
		[...controller.messages].reverse().find((message) => message.role === 'assistant')?.id
	);

	// Follow the stream only while already at the bottom; scrolling up
	// stops the follow so a reply never yanks the view away. Smooth
	// scrolling is used only when reduced motion is not requested.
	$effect(() => {
		const last = controller.messages[controller.messages.length - 1];
		void controller.messages.length;
		void last?.text;
		void last?.status;
		if (scrollerElement && stickToBottom) {
			try {
				scrollerElement.scrollTo({
					top: scrollerElement.scrollHeight,
					behavior: reducedMotion ? 'auto' : 'smooth'
				});
			} catch {
				// Environments without Element.scrollTo still follow the stream.
				scrollerElement.scrollTop = scrollerElement.scrollHeight;
			}
		}
	});

	function handleScroll(): void {
		const el = scrollerElement;
		if (!el) return;
		stickToBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
	}

	function focusComposer(): void {
		composerElement?.focus();
		try {
			const end = composerElement?.value.length ?? 0;
			composerElement?.setSelectionRange(end, end);
		} catch {
			// Some input types reject selection APIs; focus alone is enough.
		}
	}

	function sendPrompt(text: string): void {
		if (!controller.send(text)) return;
		draft = '';
		editingEarlier = false;
		stickToBottom = true;
		focusComposer();
	}

	function submitDraft(): void {
		sendPrompt(draft);
	}

	function handleComposerKeydown(event: KeyboardEvent): void {
		// IME-safe: never send while an IME composition is in flight
		// (isComposing, plus the legacy 229 key code some browsers send).
		if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && event.keyCode !== 229) {
			event.preventDefault();
			submitDraft();
		}
	}

	function handleEdit(text: string): void {
		draft = text;
		editingEarlier = true;
		focusComposer();
	}

	function cancelEdit(): void {
		draft = '';
		editingEarlier = false;
		focusComposer();
	}

	async function confirmClear(): Promise<void> {
		controller.clear();
		clearOpen = false;
		draft = '';
		editingEarlier = false;
		stickToBottom = true;
		await tick();
		focusComposer();
	}

	function isLastAssistant(message: AiMessageType): boolean {
		return message.role === 'assistant' && message.id === lastAssistantId;
	}

	const previewFile = $derived(SAMPLE_FILES.find((file) => file.path === previewPath) ?? null);
	const previewLineCount = $derived(
		previewFile === null ? 0 : previewFile.content.split('\n').length
	);

	/**
	 * Put the selected bundled path into the local draft so the user
	 * can ask about it. Nothing is sent: the path only becomes part
	 * of the question if (and when) the user presses Send.
	 */
	function insertPreviewPath(): void {
		if (previewFile === null) return;
		const separator = draft === '' || draft.endsWith(' ') || draft.endsWith('\n') ? '' : ' ';
		draft = `${draft}${separator}${previewFile.path}`.slice(0, MAX_PROMPT_CHARS);
		filesSheetOpen = false;
		void tick().then(focusComposer);
	}

	function summarizePreview(): void {
		if (previewFile === null) return;
		filesSheetOpen = false;
		sendPrompt(`Summarize ${previewFile.path}`);
	}
</script>

{#snippet filePanel(treeIdPrefix: string)}
	<h2 class="text-sm font-semibold">Bundled sample files</h2>
	<p class="mt-1 text-xs leading-5 text-muted-foreground">
		The only sources answers come from. Choose a file to preview it here.
	</p>
	<div class="mt-2">
		<WorkspaceFileTree
			files={SAMPLE_FILES}
			selectedPath={previewPath}
			idPrefix={treeIdPrefix}
			ariaLabel="Sample file tree"
			onActivateFile={(path) => (previewPath = path)}
		/>
	</div>
	{#if previewFile === null}
		<p class="mt-3 text-xs leading-5 text-muted-foreground">
			Select a file in the tree to preview its bundled text.
		</p>
	{:else}
		<div class="hairline mt-3 rounded-none p-3" data-vael-part="ai-file-preview">
			<h3 class="font-mono text-xs font-medium break-all">{previewFile.path}</h3>
			<p class="mt-0.5 text-xs text-muted-foreground">
				{previewLineCount} lines · bundled text, read only
			</p>
			<pre
				class="mt-2 max-h-56 overflow-auto bg-[var(--vael-bg-sunken)] p-2 font-mono text-[11px] leading-4 whitespace-pre">{previewFile.content}</pre>
			<div class="mt-3 flex flex-wrap gap-2">
				<Button
					size="sm"
					class="h-11 min-h-11 px-3"
					disabled={controller.busy}
					aria-label={`Summarize ${previewFile.path}`}
					onclick={summarizePreview}
				>
					Summarize
				</Button>
				<Button
					variant="outline"
					size="sm"
					class="h-11 min-h-11 px-3"
					aria-label={`Insert ${previewFile.path} into question`}
					onclick={insertPreviewPath}
				>
					Insert path
				</Button>
			</div>
		</div>
	{/if}
	<Separator class="my-4" />
	<h2 class="text-sm font-semibold">How answers are made</h2>
	<p class="mt-1 text-xs leading-5 text-muted-foreground">
		Your question is searched as plain text in the files above. Answers quote matching lines,
		summarize a file’s headings, exports, and keys, or copy a function’s code exactly — each with
		its source line. Nothing is sent to a network, stored, or executed; prompts and drafts stay in
		this tab.
	</p>
	<Separator class="my-4" />
	<p class="text-xs leading-5 text-muted-foreground">
		This page makes no network requests. Clearing the conversation removes the transcript; reloading
		the page starts again.
	</p>
{/snippet}

<section
	data-vael-part="ai-elements"
	aria-label="AI elements"
	class="flex min-h-0 flex-1 flex-col bg-background"
>
	<header class="hairline-b shrink-0 px-4 py-3">
		<ComponentPageHeader
			title="AI elements"
			description="Notebook assistant — answered from the bundled sample files."
		>
			{#snippet actions()}
				<p
					class="shrink-0 rounded-none border border-[var(--vael-border-default)] px-2.5 py-1 text-xs font-medium"
				>
					Local demo · no model connected
				</p>
				<Button
					variant="outline"
					size="sm"
					class="h-11 min-h-11 shrink-0 px-3 lg:hidden"
					aria-label="Open bundled sample files"
					onclick={() => (filesSheetOpen = true)}
				>
					<Files />
					Sample files
				</Button>
				<Button
					variant="ghost"
					size="sm"
					class="h-11 min-h-11 shrink-0 px-2"
					disabled={controller.busy || controller.messages.length === 0}
					onclick={() => (clearOpen = true)}
				>
					<Trash2 />
					Clear conversation
				</Button>
			{/snippet}
		</ComponentPageHeader>
	</header>

	<div class="flex min-h-0 flex-1">
		<div class="flex min-w-0 flex-1 flex-col">
			<div
				bind:this={scrollerElement}
				role="log"
				aria-label="Conversation transcript"
				class={`min-h-0 flex-1 overflow-y-auto ${controller.messages.length === 0 ? 'flex flex-col justify-center' : ''}`}
				onscroll={handleScroll}
			>
				{#if controller.messages.length === 0}
					<div class="px-4 py-6">
						<div class="max-w-prose space-y-4">
							<p class="text-sm leading-6">
								Ask about the sample notebook files. Answers quote the exact lines they come from —
								nothing is sent anywhere or stored.
							</p>
							<div class="flex flex-col items-stretch gap-2">
								{#each EXAMPLE_PROMPTS as prompt (prompt)}
									<Button
										variant="outline"
										class="h-auto min-h-11 justify-start px-3 text-left whitespace-normal"
										onclick={() => sendPrompt(prompt)}
									>
										{prompt}
									</Button>
								{/each}
							</div>
						</div>
					</div>
				{:else}
					{#each controller.messages as message, index (message.id)}
						<div class={index < controller.messages.length - 1 ? 'hairline-b' : ''}>
							<AiMessage
								{message}
								isLastAssistant={isLastAssistant(message)}
								busy={controller.busy}
								onEdit={handleEdit}
								onRegenerate={(id) => controller.regenerate(id)}
								onFollowUp={sendPrompt}
							/>
						</div>
					{/each}
				{/if}
			</div>

			<form
				class="hairline-t shrink-0 px-3 py-3 sm:px-4"
				onsubmit={(event) => {
					event.preventDefault();
					submitDraft();
				}}
			>
				{#if editingEarlier}
					<div class="flex items-center gap-2 pb-2">
						<p class="text-xs text-muted-foreground">
							Editing an earlier question — sending adds a new turn.
						</p>
						<Button
							variant="ghost"
							size="sm"
							class="ml-auto h-11 min-h-11 shrink-0 px-2"
							type="button"
							onclick={cancelEdit}
						>
							<X />
							Cancel edit
						</Button>
					</div>
				{/if}
				<label class="sr-only" for="ai-composer">Question for the notebook assistant</label>
				<Textarea
					id="ai-composer"
					bind:ref={composerElement}
					bind:value={draft}
					rows={3}
					maxlength={MAX_PROMPT_CHARS}
					placeholder="Ask about the sample files — e.g. how does literal search work?"
					class="max-h-40 min-h-16 resize-none"
					aria-describedby="ai-composer-hint"
					onkeydown={handleComposerKeydown}
				/>
				<div class="flex items-center gap-2 pt-2">
					<p id="ai-composer-hint" class="text-xs text-muted-foreground">
						Enter to send · Shift+Enter for a new line
					</p>
					{#if draft.length > 850}
						<p class="text-xs text-muted-foreground tabular-nums">
							{draft.length}/{MAX_PROMPT_CHARS}
						</p>
					{/if}
					<div class="ml-auto flex items-center gap-2">
						{#if controller.busy}
							<Button
								type="button"
								variant="outline"
								class="h-11 min-h-11 px-3"
								onclick={() => controller.stop()}
							>
								<Square />
								Stop
							</Button>
						{:else}
							<Button type="submit" class="h-11 min-h-11 px-3" disabled={draft.trim() === ''}>
								<SendHorizontal />
								Send
							</Button>
						{/if}
					</div>
				</div>
			</form>
		</div>

		<aside
			aria-label="Bundled sample files"
			class="hairline-l hidden w-[300px] shrink-0 flex-col overflow-y-auto p-4 lg:flex"
		>
			{@render filePanel('ai')}
		</aside>
	</div>
</section>

<Sheet.Root bind:open={filesSheetOpen}>
	<Sheet.Content side="right" class="w-[85vw] max-w-[340px] gap-0 p-0">
		<Sheet.Header class="hairline-b px-4 py-3">
			<Sheet.Title>Bundled sample files</Sheet.Title>
			<Sheet.Description class="sr-only">
				Preview a bundled file or insert its path into your question
			</Sheet.Description>
		</Sheet.Header>
		<div class="min-h-0 flex-1 overflow-y-auto p-4">
			{@render filePanel('ai-sheet')}
		</div>
	</Sheet.Content>
</Sheet.Root>

<AlertDialog.Root bind:open={clearOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Clear this conversation?</AlertDialog.Title>
			<AlertDialog.Description>
				Every question and answer shown here will be removed. Nothing was sent anywhere or stored,
				so there is nothing else to delete.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel class="min-h-11">Keep conversation</AlertDialog.Cancel>
			<AlertDialog.Action
				variant="destructive-solid"
				class="min-h-11"
				onclick={() => void confirmClear()}
			>
				Clear conversation
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
