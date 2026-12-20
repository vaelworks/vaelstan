<script lang="ts">
	import type { ChatController } from '#lib/chat/controller.svelte.js';
	import ChatMessageBody from '#lib/components/chat/ChatMessageBody.svelte';
	import ChatSidebar from '#lib/components/chat/ChatSidebar.svelte';
	import { EXAMPLE_PROMPTS, MAX_PROMPT_CHARS } from '#lib/components/ai-elements/engine.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { PanelLeft, SendHorizontal, Square, X } from '@lucide/svelte';
	import { onMount, tick } from 'svelte';

	interface Props {
		controller: ChatController;
		onClose: () => void;
	}

	let { controller, onClose }: Props = $props();

	let composerElement = $state<HTMLTextAreaElement | null>(null);
	let scrollerElement = $state<HTMLDivElement | null>(null);
	let stickToBottom = $state(true);
	let sidebarOpen = $state(false);

	// Cross-tab storage sync lives on the controller (shell-owned), not
	// here, so it keeps reconciling after navigating away from /chat.
	onMount(() => {
		composerElement?.focus();
	});

	// Follow the stream only while the reader is already at the bottom;
	// scrolling up stops the follow so a reply never yanks the view away.
	$effect(() => {
		const last = controller.messages[controller.messages.length - 1];
		void controller.messages.length;
		void last?.text;
		void last?.status;
		if (scrollerElement && stickToBottom) {
			scrollerElement.scrollTop = scrollerElement.scrollHeight;
		}
	});

	const lastAssistantId = $derived(
		[...controller.messages].reverse().find((message) => message.role === 'assistant')?.id
	);
	const isLocal = $derived(controller.engine === 'local');

	function handleScroll(): void {
		const el = scrollerElement;
		if (!el) return;
		stickToBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
	}

	function handleResize(): void {
		if (scrollerElement && stickToBottom) {
			scrollerElement.scrollTop = scrollerElement.scrollHeight;
		}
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

	function submitPrompt(text: string): void {
		if (text.trim() === '' || controller.busy) return;
		stickToBottom = true;
		void controller.send(text);
		focusComposer();
	}

	function submit(): void {
		submitPrompt(controller.draft);
	}

	function handleComposerKeydown(event: KeyboardEvent): void {
		// IME-safe: never send while an IME composition is in flight.
		if (event.key === 'Enter' && !event.shiftKey && !event.isComposing && event.keyCode !== 229) {
			event.preventDefault();
			submit();
		}
	}
	// No window-level Escape handler: Escape dismisses only the top
	// dialog/drawer (bits-ui), never the whole chat view. Focus returns
	// to the triggering control when a dialog/sheet closes.
	let conflictAlertEl = $state<HTMLDivElement | null>(null);
	let suppressSheetRefocus = false;
	function handleSheetOpenChange(next: boolean): void {
		sidebarOpen = next;
		if (!next && !suppressSheetRefocus) {
			void tick().then(() => {
				document.getElementById('chat-conversations-trigger')?.focus();
			});
		}
		suppressSheetRefocus = false;
	}

	// A failure raised from inside the conversations sheet (e.g. a
	// deletion that did not occur) must not stay hidden behind the
	// drawer: close the sheet and move focus to the alert in the main
	// view, where the retained record can be reopened and inspected.
	// svelte-ignore state_referenced_locally
	let lastConflict: string | null = controller.storageConflict;
	$effect(() => {
		const conflict = controller.storageConflict;
		if (conflict !== null && conflict !== lastConflict) {
			lastConflict = conflict;
			if (sidebarOpen) {
				suppressSheetRefocus = true;
				sidebarOpen = false;
				void tick().then(() => {
					conflictAlertEl?.focus();
				});
			}
		} else if (conflict === null) {
			lastConflict = null;
		}
	});
</script>

<svelte:window onresize={handleResize} />

<section data-vael-part="chat" aria-label="Chat" class="flex h-full min-h-0 flex-col bg-background">
	<div class="flex min-h-0 flex-1">
		<div class="flex min-w-0 flex-1 flex-col">
			<header class="hairline-b flex min-h-12 shrink-0 items-center gap-2 px-3 py-1">
				<Button
					id="chat-conversations-trigger"
					variant="ghost"
					size="sm"
					class="h-11 min-h-11 w-11 shrink-0 px-2 min-[480px]:w-auto lg:hidden"
					aria-label="Open conversations"
					onclick={() => (sidebarOpen = true)}
				>
					<PanelLeft />
					<span class="hidden min-[480px]:inline">Conversations</span>
				</Button>
				<h2 class="shrink-0 text-sm font-semibold">Chat</h2>
				{#if isLocal}
					<span
						class="min-w-0 truncate rounded-none border border-[var(--vael-border-default)] px-2.5 py-1 text-xs font-medium"
						title="Local demo · no model connected"
					>
						Local demo · no model connected
					</span>
				{:else}
					<span class="min-w-0 truncate text-xs text-muted-foreground">Local server</span>
				{/if}
				<div class="ml-auto flex items-center gap-1">
					<Button
						variant="ghost"
						size="icon-sm"
						class="h-11 min-h-11 w-11"
						aria-label="Close chat"
						onclick={onClose}
					>
						<X />
					</Button>
				</div>
			</header>

			{#if controller.historyChoice === null}
				<section
					aria-label="Saving chat history"
					class="hairline-b shrink-0 space-y-2 bg-[var(--vael-bg-sunken)] px-3 py-2.5"
				>
					<p class="text-sm leading-5">
						{#if isLocal}
							Answers here are made locally from the bundled sample files — nothing is sent to a
							server. You can also save this conversation history in this browser (up to 20
							conversations; messages over 8000 characters are saved truncated and marked) so it
							survives a reload. Nothing is stored until you choose.
						{:else}
							Only the text you type is sent to the local server; workspace files are never shared
							automatically. You can also save the transcript in this browser (up to 20
							conversations; messages over 8000 characters are saved truncated and marked) so it
							survives a reload — the server conversation itself is never stored. Nothing is stored
							until you choose.
						{/if}
					</p>
					<div class="flex flex-wrap gap-2">
						<Button
							size="sm"
							class="h-11 min-h-11 px-3"
							onclick={() => void controller.setHistoryChoice('save')}
						>
							Save in this browser
						</Button>
						<Button
							variant="outline"
							size="sm"
							class="h-11 min-h-11 px-3"
							onclick={() => void controller.setHistoryChoice('ephemeral')}
						>
							Keep private — don’t save
						</Button>
					</div>
				</section>
			{/if}

			{#if controller.isRestoredTranscript}
				<p
					role="status"
					class="hairline-b shrink-0 bg-[var(--vael-bg-sunken)] px-3 py-2 text-xs leading-5 text-muted-foreground"
				>
					{#if controller.activeConversation?.restored}
						Saved transcript — the server conversation is not stored, so it can’t be resumed. Your
						next message starts a new server conversation; this saved copy stays as-is.
					{:else}
						This transcript is no longer attached to its server conversation. Your next message
						starts a new server conversation here.
					{/if}
				</p>
			{/if}

			{#if controller.historyChoice === 'ephemeral' && controller.activeConversation?.origin !== 'private' && controller.messages.length > 0}
				<p
					role="status"
					class="hairline-b shrink-0 bg-[var(--vael-bg-sunken)] px-3 py-2 text-xs leading-5 text-muted-foreground"
				>
					Previously saved conversation — sending while private starts a new private conversation.
					This saved copy stays in this browser until you delete it.
				</p>
			{/if}

			{#if controller.storageConflict !== null}
				<div
					bind:this={conflictAlertEl}
					tabindex="-1"
					role="alert"
					data-vael-part="status-alert"
					class="hairline-b flex shrink-0 items-center gap-2 bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)] focus-visible:outline-2 focus-visible:outline-[var(--vael-status-danger)]"
				>
					<p class="min-w-0 flex-1">{controller.storageConflict}</p>
					<Button
						variant="ghost"
						size="sm"
						class="h-11 min-h-11 shrink-0 px-2"
						onclick={() => controller.dismissStorageConflict()}
					>
						Dismiss
					</Button>
				</div>
			{/if}

			{#if controller.storageError !== null}
				<div
					role="alert"
					data-vael-part="status-alert"
					class="hairline-b flex shrink-0 items-center gap-2 bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)]"
				>
					<p class="min-w-0 flex-1">{controller.storageError}</p>
					<Button
						variant="ghost"
						size="sm"
						class="h-11 min-h-11 shrink-0 px-2"
						onclick={() => controller.dismissStorageError()}
					>
						Dismiss
					</Button>
				</div>
			{/if}

			{#if controller.errorMessage !== null}
				<div
					role="alert"
					data-vael-part="status-alert"
					class="hairline-b flex shrink-0 items-center gap-2 bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)]"
				>
					<p class="min-w-0 flex-1">{controller.errorMessage}</p>
					{#if controller.canRetry}
						<Button
							variant="outline"
							size="sm"
							class="h-11 min-h-11 shrink-0 px-2"
							onclick={() => controller.retryLast()}
						>
							Try again
						</Button>
					{/if}
				</div>
			{/if}

			<div
				bind:this={scrollerElement}
				role="log"
				aria-label="Conversation transcript"
				class="min-h-0 flex-1 overflow-y-auto"
				onscroll={handleScroll}
			>
				{#if controller.messages.length === 0}
					<div class="space-y-3 px-4 py-6 text-sm text-muted-foreground">
						<p>No messages yet.</p>
						{#if isLocal}
							<p>
								Ask about the sample workspace files. Answers are made locally from those files — no
								model is connected and nothing leaves this browser.
							</p>
							<div class="flex flex-col items-stretch gap-2">
								{#each EXAMPLE_PROMPTS as prompt (prompt)}
									<Button
										variant="outline"
										class="h-auto min-h-11 justify-start px-3 text-left whitespace-normal"
										disabled={controller.busy}
										onclick={() => submitPrompt(prompt)}
									>
										{prompt}
									</Button>
								{/each}
							</div>
						{:else}
							<p>
								Ask a question about this project. Only the text you type is sent — workspace files
								are not shared automatically.
							</p>
						{/if}
					</div>
				{:else}
					{#each controller.messages as message, index (message.id)}
						<article class="px-4 py-3 {index < controller.messages.length - 1 ? 'hairline-b' : ''}">
							<ChatMessageBody
								{message}
								isLastAssistant={message.id === lastAssistantId}
								retryable={controller.retryAssistantId === message.id}
								busy={controller.busy}
								onRetry={() => controller.retryLast()}
							/>
						</article>
					{/each}
				{/if}
			</div>

			<form
				class="hairline-t shrink-0 px-3 py-3"
				onsubmit={(event) => {
					event.preventDefault();
					submit();
				}}
			>
				<label class="sr-only" for="chat-composer">Chat message</label>
				<Textarea
					id="chat-composer"
					bind:ref={composerElement}
					value={controller.draft}
					rows={3}
					maxlength={isLocal ? MAX_PROMPT_CHARS : undefined}
					placeholder={isLocal
						? 'Ask about the sample files — e.g. how does literal search work?'
						: 'Message the local chat server'}
					class="max-h-40 min-h-16 resize-none"
					aria-describedby="chat-composer-hint"
					oninput={(event) => controller.setDraft(event.currentTarget.value)}
					onkeydown={handleComposerKeydown}
				/>
				<div class="flex items-center gap-2 pt-2">
					<p id="chat-composer-hint" class="text-xs text-muted-foreground">
						Enter to send · Shift+Enter for a new line
					</p>
					{#if isLocal && controller.draft.length > 850}
						<p class="text-xs text-muted-foreground tabular-nums">
							{controller.draft.length}/{MAX_PROMPT_CHARS}
						</p>
					{/if}
					<div class="ml-auto flex items-center gap-2">
						{#if controller.busy}
							<Button
								type="button"
								variant="outline"
								size="sm"
								class="h-11 min-h-11 px-3"
								onclick={() => controller.stop()}
							>
								<Square />
								Stop
							</Button>
						{:else}
							<Button
								type="submit"
								size="sm"
								class="h-11 min-h-11 px-3"
								disabled={controller.draft.trim() === ''}
							>
								<SendHorizontal />
								Send
							</Button>
						{/if}
					</div>
				</div>
			</form>
		</div>

		<aside aria-label="Conversations" class="hairline-l hidden w-[280px] shrink-0 flex-col lg:flex">
			<ChatSidebar {controller} />
		</aside>
	</div>

	<Sheet.Root open={sidebarOpen} onOpenChange={handleSheetOpenChange}>
		<Sheet.Content side="left" class="w-[85vw] max-w-[320px] gap-0 p-0">
			<Sheet.Header class="hairline-b px-4 py-3">
				<Sheet.Title>Conversations</Sheet.Title>
				<Sheet.Description class="sr-only">Saved and current chat conversations</Sheet.Description>
			</Sheet.Header>
			<ChatSidebar {controller} onConversationChosen={() => (sidebarOpen = false)} />
		</Sheet.Content>
	</Sheet.Root>
</section>
