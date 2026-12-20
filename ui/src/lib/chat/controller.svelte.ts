import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import type { BackendMode } from '#lib/capability.js';
import {
	buildLocalAnswer,
	MAX_PROMPT_CHARS,
	type LocalAnswer
} from '#lib/components/ai-elements/engine.js';
import { ChatApiError, isAbortError, newTurnId, streamChatTurn } from './client.js';
import {
	CHAT_HISTORY_CHOICE_KEY_PREFIX,
	CHAT_HISTORY_LIMITS,
	CHAT_HISTORY_STORAGE_KEY_PREFIX,
	deriveConversationTitle,
	loadHistory,
	loadHistoryChoice,
	saveHistory,
	trimMessages,
	type ChatHistoryChoice,
	type ChatHistoryMode,
	type ChatHistoryStorage,
	type StoredChatMessage,
	type StoredConversation
} from './history.js';

/** Lifecycle of one message in the transcript. */
export type ChatMessageStatus = 'streaming' | 'done' | 'error' | 'cancelled' | 'interrupted';

/** One message in the transcript. Rendered as text only, never HTML. */
export interface ChatMessage {
	id: string;
	role: 'user' | 'assistant';
	text: string;
	status: ChatMessageStatus;
	/** Generic server/local message shown under a failed assistant turn. */
	errorText?: string;
	/** True when the saved copy was cut at the per-message cap (see history). */
	truncated?: boolean;
	/** Epoch milliseconds when the message was appended. */
	createdAt: number;
}

/** Which conversation list this controller is showing. */
export type ChatConversationMode = ChatHistoryMode;

/** Retry state scoped to one conversation/turn (never shared across them). */
export interface ChatRetryState {
	userText: string;
	/** Assistant placeholder to reuse, or null after a pre-stream rejection. */
	assistantId: string | null;
}

/**
 * In-memory conversation: stored shape, but messages may still stream.
 * Runtime-only fields (`origin`, `bannerError`, `retry`, `restored`,
 * `attachedLive`) are never persisted.
 */
export type ChatConversation = Omit<StoredConversation, 'messages'> & {
	messages: ChatMessage[];
	/**
	 * `saved`: this record is (or will be) in browser storage.
	 * `private`: session-only — never written, even if saving is later
	 * re-enabled, until the user explicitly saves this conversation.
	 */
	origin?: 'saved' | 'private';
	/** Pre-stream failure banner belonging to this conversation only. */
	bannerError?: string;
	/** This conversation's user-action retry state, if any. */
	retry?: ChatRetryState | null;
};
/** Which answer engine a send uses. Server is the only network path. */
export type ChatEngine = 'server' | 'local';

/** Stable turn outcome codes reported to the optional finish hook. */
export type ChatTurnOutcome = 'ok' | 'error' | 'cancelled';

/** Minimal Web Locks surface the controller needs (injectable in tests). */
export interface ChatLockManager {
	request<T>(
		name: string,
		options: { mode: 'exclusive' },
		callback: (lock: { name: string }) => Promise<T> | T
	): Promise<T>;
}

/** Shown when cross-tab coordination is unavailable: fail-closed, memory-only. */
export const CHAT_HISTORY_MEMORY_ONLY_ERROR =
	'Cross-tab sync is unavailable in this browser, so chat history is kept only in memory this session. History already saved in this browser is unchanged.';

/** Shown when the stored envelope cannot be verified: nothing is overwritten. */
export const CHAT_HISTORY_UNVERIFIED_ERROR =
	'Saved chat history could not be verified, so nothing was overwritten. This conversation stays in memory; use “Delete saved history” to discard the saved copy.';

interface ChatControllerOptions {
	fetchFn?: typeof fetch;
	turnIdFn?: () => string;
	/**
	 * Answer engine override (tests, and the static route via
	 * {@link ChatController.configure}). Defaults to `server`.
	 */
	engine?: ChatEngine;
	/** History namespace override; defaults to the engine's mode. */
	mode?: ChatConversationMode;
	/** Storage override for tests; defaults to `localStorage`. */
	storage?: ChatHistoryStorage | null;
	/**
	 * Web Locks override for tests. Defaults to `navigator.locks`;
	 * `null` (or a missing API) means coordination is unavailable and
	 * history fails closed to memory-only.
	 */
	locks?: ChatLockManager | null;
	/** Local-demo answer builder override (tests inject failures). */
	buildLocalAnswerFn?: (prompt: string) => LocalAnswer;
	/** Milliseconds between revealed local-answer chunks. */
	localIntervalMs?: number;
	/** Words revealed per local-answer tick. */
	localWordsPerTick?: number;
	/** Clock override (tests). */
	nowFn?: () => number;
	/**
	 * Optional hook called when a turn settles as error or cancelled with
	 * the stable outcome code only (never the prompt, reply, or turn id,
	 * and never for a successful turn) so the shell can record
	 * closed-vocabulary local activity.
	 */
	onTurnFinished?: (outcome: ChatTurnOutcome) => void;
}

/** Fixed local-demo reveal pacing (same feel as the AI elements sample). */
const DEFAULT_LOCAL_INTERVAL_MS = 55;
const DEFAULT_LOCAL_WORDS_PER_TICK = 4;
/** Minimum gap between during-stream history writes. */
const PERSIST_THROTTLE_MS = 250;

/** Split answer text into whitespace-preserving chunks of whole words. */
function chunkWords(text: string, wordsPerTick: number): string[] {
	const tokens = text.split(/(\s+)/).filter((token) => token !== '');
	const chunks: string[] = [];
	let current = '';
	let words = 0;
	for (const token of tokens) {
		current += token;
		if (token.trim() !== '') words += 1;
		if (words >= wordsPerTick) {
			chunks.push(current);
			current = '';
			words = 0;
		}
	}
	if (current !== '') chunks.push(current);
	return chunks;
}

/** Fence token for a local answer's code excerpt label. */
function fenceLang(answer: LocalAnswer): string {
	const label = answer.code?.language.toLowerCase() ?? 'text';
	return /^[a-z][a-z0-9]*$/.test(label) ? label : 'text';
}

/**
 * Full local-demo reply text: the answer body, then any exact code excerpt
 * as a fenced block, then cited source lines as plain text. This is the
 * stored/rendered form, so a saved local conversation reads the same after
 * reload as it did when live.
 */
function localAnswerText(answer: LocalAnswer): string {
	const parts: string[] = [answer.body];
	if (answer.code) {
		parts.push(`\`\`\`${fenceLang(answer)}\n${answer.code.code}\n\`\`\``);
	}
	if (answer.sources.length > 0) {
		const lines = answer.sources.map(
			(source) => `${source.path}:${source.line} — “${source.excerpt}”`
		);
		parts.push(`Sources:\n${lines.join('\n')}`);
	}
	return parts.join('\n\n');
}

function resolveLocks(): ChatLockManager | null {
	try {
		const nav = globalThis.navigator as { locks?: ChatLockManager } | undefined;
		return nav?.locks ?? null;
	} catch {
		return null;
	}
}

/** Controllers listening for cross-tab storage changes (shell-lifetime). */
const liveControllers = new SvelteSet<ChatController>();
let storageListenerAttached = false;

/**
 * Attach the single shared `storage` listener (once). It lives on the
 * controller, not the pane, so reconciliation keeps working after the
 * user navigates away from `/chat` — the shell owns the controller.
 */
function ensureStorageListener(): void {
	if (storageListenerAttached || typeof globalThis.window === 'undefined') return;
	storageListenerAttached = true;
	globalThis.window.addEventListener('storage', (event) => {
		for (const controller of [...liveControllers]) controller.onStorageEvent(event);
	});
}

/**
 * Chat state for `/chat`: conversations, drafts, one in-flight turn, and
 * (only after the user's per-mode choice) bounded browser-local history.
 *
 * Lives in the persistent shell (not the pane) so closing and reopening
 * the view keeps conversations and per-conversation drafts. One turn at a
 * time; `stop()` aborts the server fetch or the local reveal timer.
 * Failures never retry on their own: {@link ChatController.retryLast} runs
 * only from an explicit user action, always with a fresh turn id, and
 * retry/banner state is scoped to the conversation that failed.
 *
 * Engines: `server` sends one non-retried SSE turn to the same-origin
 * loopback backend (existing behaviour, unchanged). `local` answers from
 * the bundled deterministic sample engine with no network at all. The
 * route sets both via {@link ChatController.configure}; a server failure
 * is never silently answered by the local engine.
 *
 * History and provenance: separate per mode, loaded on `configure`. The
 * server conversation id and turn ids live in memory only and are never
 * stored, so a saved server transcript is not proof the provider session
 * still exists — after reload it is a restored transcript, and sending
 * in it starts a new server conversation in a new local conversation
 * (see `isRestoredTranscript`). Turning saving off does not delete
 * previously saved records (disclosed explicitly in the UI, deletable
 * via “Delete saved history”); conversations created while private stay
 * private even after saving is re-enabled, until explicitly saved.
 *
 * Cross-tab safety: **every** write (normal persist, rename, delete,
 * clear, choice change) runs as a single read-check-write inside the
 * per-mode Web Lock — there are no unlocked writes. The stored envelope
 * carries a monotonic per-mode `generation`, advanced by deletions,
 * clears, and privacy changes. A writer that finds the generation moved
 * since its last synced snapshot re-merges three-way (snapshot vs
 * current storage vs memory): records deleted since the snapshot are
 * never resurrected, however many deletions intervened, records this
 * tab never loaded are preserved, and a deletion of the active
 * conversation stops and discards its stream with a visible conflict.
 * The save/private choice is re-read inside the lock before every
 * write and adopted when another tab changed it. If Web Locks is
 * unavailable/denied, or the stored envelope is corrupt/unreadable,
 * writes fail closed: history stays memory-only (plainly explained in
 * the UI) and nothing is overwritten — except an explicit confirmed
 * “Delete saved history”, which may discard a corrupt envelope.
 * Tabs running older builds do not participate; reload them.
 */
export class ChatController {
	/** Conversations in the current mode, oldest first (sidebar sorts). */
	conversations = $state<ChatConversation[]>([]);
	/** Id of the conversation shown in the transcript. */
	activeId = $state<string | null>(null);
	/** History namespace currently loaded. */
	mode = $state<ChatConversationMode>('server');
	/** Answer engine sends use. */
	engine = $state<ChatEngine>('server');
	/** True while a turn is streaming. */
	busy = $state(false);
	/** Per-mode persistence choice; null means the user has not chosen yet. */
	historyChoice = $state<ChatHistoryChoice | null>(null);
	/** History read/write problem to show, or null when clean. */
	storageError = $state<string | null>(null);
	/** Cross-tab conflict to show (e.g. active conversation deleted elsewhere). */
	storageConflict = $state<string | null>(null);
	/** Conversations currently on disk for this mode (incl. not loaded). */
	diskSavedCount = $state(0);
	/** Composer draft for the active conversation. */
	draft = $state('');

	#serverConversationId: string | null = null;
	#liveConversationId: string | null = null;
	#abortController: AbortController | null = null;
	#generation = 0;
	#configuredMode: BackendMode | null = null;
	#drafts = new SvelteMap<string, string>();
	/** Ids deleted in this tab whose locked delete has not landed yet. */
	#localDeletedIds = new SvelteSet<string>();
	#diskSavedIds: string[] = [];
	#pendingSync = false;
	#lastSyncFingerprint = '';
	#baseGeneration = 0;
	#basePrivacyRevision = 0;
	#pendingPersists = 0;
	/**
	 * Stored choice value at a failed ephemeral commit: while storage
	 * still holds exactly this value, adoption must not revert the
	 * locally applied fail-closed ephemeral. Undefined = no override.
	 */
	#failedChoiceBase: ChatHistoryChoice | null | undefined = undefined;
	#baseRecords = new SvelteMap<string, StoredConversation>();
	#coordinationFailed = false;
	#writeChain: Promise<void> = Promise.resolve();
	#streamingUserText = '';
	#localTimer: ReturnType<typeof setInterval> | null = null;
	#localFinish: ((outcome: ChatTurnOutcome) => void) | null = null;
	#lastPersistAt = 0;

	#fetchFn?: typeof fetch;
	#turnIdFn: () => string;
	#storage: ChatHistoryStorage | null | undefined;
	#locksManager: ChatLockManager | null;
	#buildLocalAnswerFn: (prompt: string) => LocalAnswer;
	#localIntervalMs: number;
	#localWordsPerTick: number;
	#nowFn: () => number;
	#onTurnFinished?: (outcome: ChatTurnOutcome) => void;

	constructor(options: ChatControllerOptions = {}) {
		this.#fetchFn = options.fetchFn;
		this.#turnIdFn = options.turnIdFn ?? newTurnId;
		this.engine = options.engine ?? 'server';
		this.mode = options.mode ?? (this.engine === 'local' ? 'local' : 'server');
		this.#storage = options.storage;
		this.#locksManager = options.locks !== undefined ? options.locks : resolveLocks();
		this.#buildLocalAnswerFn = options.buildLocalAnswerFn ?? ((prompt) => buildLocalAnswer(prompt));
		this.#localIntervalMs = Math.max(1, options.localIntervalMs ?? DEFAULT_LOCAL_INTERVAL_MS);
		this.#localWordsPerTick = Math.max(
			1,
			options.localWordsPerTick ?? DEFAULT_LOCAL_WORDS_PER_TICK
		);
		this.#nowFn = options.nowFn ?? (() => Date.now());
		this.#onTurnFinished = options.onTurnFinished;
		const fresh = this.#freshConversation();
		this.conversations = [fresh];
		this.activeId = fresh.id;
	}

	/** The conversation shown in the transcript, if any. */
	get activeConversation(): ChatConversation | undefined {
		return this.conversations.find((conversation) => conversation.id === this.activeId);
	}

	/** Messages of the active conversation, oldest first. */
	get messages(): ChatMessage[] {
		return this.activeConversation?.messages ?? [];
	}

	/** True once the active conversation has any message. */
	get hasConversation(): boolean {
		return this.messages.length > 0;
	}

	/** Pre-stream failure banner for the active conversation (scoped). */
	get errorMessage(): string | null {
		return this.activeConversation?.bannerError ?? null;
	}

	set errorMessage(value: string | null) {
		const active = this.activeConversation;
		if (active) active.bannerError = value ?? undefined;
	}

	/**
	 * True when the active server transcript has no live server session
	 * attached (restored from storage, or detached by switching away).
	 * Sending then starts a new server conversation — see the class doc.
	 */
	get isRestoredTranscript(): boolean {
		const active = this.activeConversation;
		return (
			this.engine === 'server' &&
			active !== undefined &&
			active.messages.length > 0 &&
			active.id !== this.#liveConversationId
		);
	}

	/** True when the active conversation has a retryable turn. */
	get canRetry(): boolean {
		return !this.busy && this.activeConversation?.retry != null;
	}

	/** Assistant message id the active conversation's retry would reuse. */
	get retryAssistantId(): string | null {
		return this.activeConversation?.retry?.assistantId ?? null;
	}

	/**
	 * Point the controller at a build mode: `static` selects the local
	 * demo engine and the `local` history namespace, `server` the SSE
	 * engine and the `server` namespace. Idempotent per mode (re-syncs
	 * from storage); switching mode abandons any in-flight turn and
	 * loads that mode's history (when the user chose to save it).
	 * Called by the chat route.
	 */
	configure(buildMode: BackendMode): void {
		liveControllers.add(this);
		ensureStorageListener();
		const historyMode: ChatConversationMode = buildMode === 'static' ? 'local' : 'server';
		if (this.#configuredMode === buildMode) {
			this.mode = historyMode;
			this.engine = historyMode === 'local' ? 'local' : 'server';
			this.syncFromStorage();
			return;
		}
		this.#configuredMode = buildMode;
		this.#generation += 1;
		this.#abortController?.abort();
		this.#abortController = null;
		this.#clearLocalTimer();
		const finish = this.#localFinish;
		this.#localFinish = null;
		finish?.('cancelled');
		this.busy = false;
		this.mode = historyMode;
		this.engine = historyMode === 'local' ? 'local' : 'server';
		this.#serverConversationId = null;
		this.#liveConversationId = null;
		this.#drafts.clear();
		this.#localDeletedIds.clear();
		this.#pendingSync = false;
		this.draft = '';
		this.historyChoice = loadHistoryChoice(historyMode, this.#storage);
		const loaded = loadHistory(historyMode, this.#storage);
		this.#setBase(loaded);
		this.#diskSavedIds = loaded.conversations.map((c) => c.id);
		this.diskSavedCount = loaded.conversations.length;
		this.storageError = loaded.error;
		if (!this.#locksManager) {
			// Fail closed: without Web Locks no write is safe to make.
			this.#coordinationFailed = true;
			this.historyChoice = 'ephemeral';
			this.storageError = CHAT_HISTORY_MEMORY_ONLY_ERROR;
		}
		if (this.historyChoice === 'save') {
			this.conversations = loaded.conversations.map((conversation) =>
				this.#asChatConversation(conversation)
			);
		} else {
			// Private/undecided (or memory-only): saved records stay on
			// disk (counted above, deletable explicitly) but not loaded.
			this.conversations = [];
		}
		const first = this.conversations[0];
		if (first) {
			this.activeId = first.id;
		} else {
			const fresh = this.#freshConversation();
			this.conversations = [fresh];
			this.activeId = fresh.id;
		}
		this.#seedRetryFor(this.activeConversation);
	}

	/** Stop listening for cross-tab changes and abort any in-flight turn. */
	dispose(): void {
		liveControllers.delete(this);
		this.#generation += 1;
		this.#abortController?.abort();
		this.#abortController = null;
		this.#clearLocalTimer();
		const finish = this.#localFinish;
		this.#localFinish = null;
		finish?.('cancelled');
		this.busy = false;
	}

	/**
	 * Handle a `storage` event from another tab: adopt its choice,
	 * honour deletions of the active conversation even mid-stream, and
	 * reconcile the list (queued while busy, applied on settle).
	 */
	onStorageEvent(event: StorageEvent): void {
		if (this.#configuredMode === null) return;
		const key = event.key;
		const isChoiceKey = key === null || key.startsWith(CHAT_HISTORY_CHOICE_KEY_PREFIX);
		const isHistoryKey =
			key === null ||
			(key.startsWith(CHAT_HISTORY_STORAGE_KEY_PREFIX) &&
				!isChoiceKey &&
				key.includes(`:${this.mode}:`));
		if (!isChoiceKey && !isHistoryKey) return;
		this.#adoptStoredChoice();
		const active = this.activeConversation;
		if (active && active.origin !== 'private' && isHistoryKey) {
			const loaded = loadHistory(this.mode, this.#storage);
			if (
				!loaded.error &&
				this.#baseRecords.has(active.id) &&
				!loaded.conversations.some((c) => c.id === active.id) &&
				loaded.generation !== this.#baseGeneration &&
				!this.#localDeletedIds.has(active.id)
			) {
				this.#handleRemoteDeletion(active.id, this.busy);
				return;
			}
		}
		if (this.busy) {
			this.#pendingSync = true;
			return;
		}
		this.syncFromStorage();
	}

	// -- coordination primitives ---------------------------------------------

	#lockName(): string {
		return `vaelstan-chat-history:${this.mode}`;
	}

	/** Enter fail-closed memory-only mode and explain it in the UI. */
	#failCoordination(): void {
		this.#coordinationFailed = true;
		this.historyChoice = 'ephemeral';
		this.storageError = CHAT_HISTORY_MEMORY_ONLY_ERROR;
	}

	/**
	 * Run `fn` inside the per-mode exclusive Web Lock. Any failure to
	 * acquire (unavailable/denied) fails closed: the operation is
	 * refused and the controller switches to explained memory-only mode.
	 */
	async #withLock<T>(fn: () => Promise<T> | T): Promise<{ ok: true; value: T } | { ok: false }> {
		if (!this.#locksManager || this.#coordinationFailed) {
			this.#failCoordination();
			return { ok: false };
		}
		try {
			const value = await this.#locksManager.request(this.#lockName(), { mode: 'exclusive' }, fn);
			return { ok: true, value };
		} catch {
			this.#failCoordination();
			return { ok: false };
		}
	}

	/**
	 * Whether a stored choice may replace the in-memory one. A failed
	 * ephemeral commit sticks locally (fail closed) while storage still
	 * holds the exact value it failed against; any other stored value
	 * is a genuine new commit from another tab and adopts normally.
	 */
	#shouldAdoptChoice(stored: ChatHistoryChoice): boolean {
		if (stored === this.historyChoice) {
			this.#failedChoiceBase = undefined;
			return false;
		}
		if (this.#failedChoiceBase !== undefined && stored === this.#failedChoiceBase) return false;
		this.#failedChoiceBase = undefined;
		return true;
	}

	/** Adopt another tab's stored choice, if it differs. Returns changed. */
	#adoptStoredChoice(): boolean {
		if (this.#coordinationFailed) return false;
		const stored = loadHistoryChoice(this.mode, this.#storage);
		if (stored === null || !this.#shouldAdoptChoice(stored)) return false;
		this.#applyChoiceTransition(stored);
		return true;
	}

	/**
	 * The single path every choice change takes (storage event, sync,
	 * locked persist re-read, or this tab's own setHistoryChoice).
	 * Switching save→ephemeral while a turn is in flight or appends are
	 * unpersisted quarantines locally changed conversations to private
	 * immediately — event-first adoption must never leave a window
	 * where a later roundtrip backfills them.
	 */
	#applyChoiceTransition(next: ChatHistoryChoice): void {
		const previous = this.historyChoice;
		if (previous === next) return;
		this.historyChoice = next;
		if (previous === 'save' && next === 'ephemeral' && (this.busy || this.#pendingPersists > 0)) {
			this.#quarantineChangedConversations(this.busy);
		}
	}

	/**
	 * Fail closed on uncertain provenance: conversations changed locally
	 * since the last synced snapshot (or new since it) become private
	 * until explicitly promoted. Unchanged records keep their origin.
	 * With `markActive`, the in-flight conversation is always included:
	 * streaming persists keep advancing the base snapshot, so updatedAt
	 * alone cannot prove its newest deltas predate a privacy flip.
	 * Returns true if anything was quarantined.
	 */
	#quarantineChangedConversations(markActive = false): boolean {
		let any = false;
		for (const conversation of this.conversations) {
			if (conversation.origin === 'private') continue;
			const base = this.#baseRecords.get(conversation.id);
			if (!base || conversation.updatedAt > base.updatedAt) {
				conversation.origin = 'private';
				any = true;
			}
		}
		if (markActive && this.busy) {
			const active = this.activeConversation;
			if (active && active.origin !== 'private') {
				active.origin = 'private';
				any = true;
			}
		}
		if (any) {
			this.storageConflict =
				'History settings changed in another tab while this tab had unsynced changes. Those conversations were kept private in this tab — use Save on a conversation to save it explicitly.';
		}
		return any;
	}

	#fingerprint(loaded: ReturnType<typeof loadHistory>): string {
		return JSON.stringify({
			c: loaded.conversations,
			d: loaded.deletedIds,
			g: loaded.generation,
			p: loaded.privacyRevision
		});
	}

	/**
	 * Remember the last synced on-disk snapshot (generation + records).
	 * `adoptPrivacy=false` (used by the choice-change op itself) keeps
	 * the old privacy revision as base so the mismatch stays detectable
	 * until a normal persist/sync consumes it via quarantine.
	 */
	#setBase(loaded: ReturnType<typeof loadHistory>, adoptPrivacy = true): void {
		if (loaded.error) return;
		this.#baseGeneration = loaded.generation;
		if (adoptPrivacy) this.#basePrivacyRevision = loaded.privacyRevision;
		this.#baseRecords = new SvelteMap(loaded.conversations.map((c) => [c.id, c] as const));
		this.#lastSyncFingerprint = this.#fingerprint(loaded);
	}

	#refreshDiskProbe(): void {
		const loaded = loadHistory(this.mode, this.#storage);
		if (loaded.error) return; // keep prior base/count; caller surfaces the error
		this.#setBase(loaded);
		this.#diskSavedIds = loaded.conversations.map((c) => c.id);
		this.diskSavedCount = loaded.conversations.length;
	}

	// -- choice and drafts -------------------------------------------------

	/** Update the active conversation's draft (preserved across views). */
	setDraft(text: string): void {
		this.draft = text;
		if (this.activeId !== null) this.#drafts.set(this.activeId, text);
	}

	// -- conversation operations -------------------------------------------

	/** Start a fresh empty conversation and show it. Refused while busy. */
	newConversation(): boolean {
		if (this.busy) return false;
		this.#activateFresh();
		return true;
	}

	/** Show another conversation. Refused while busy or for unknown ids. */
	selectConversation(id: string): boolean {
		if (this.busy) return false;
		const target = this.conversations.find((conversation) => conversation.id === id);
		if (!target) return false;
		if (id === this.activeId) return true;
		this.activeId = id;
		if (id !== this.#liveConversationId) {
			// Switching away detaches the live server session; it is not
			// stored, so there is nothing to reattach later.
			this.#serverConversationId = null;
			this.#liveConversationId = null;
		}
		// Banner/retry are per-conversation: switching only reseeds the
		// target's own retry from its own last retryable turn.
		this.#seedRetryFor(target);
		this.draft = this.#drafts.get(id) ?? '';
		return true;
	}

	/** Rename a conversation (max title length). Returns false if refused. */
	async renameConversation(id: string, rawTitle: string): Promise<boolean> {
		if (this.busy) return false;
		const title = rawTitle.trim().slice(0, CHAT_HISTORY_LIMITS.maxTitleChars);
		if (title === '') return false;
		const conversation = this.conversations.find((item) => item.id === id);
		if (!conversation) return false;
		conversation.title = title;
		conversation.titleCustom = true;
		conversation.updatedAt = this.#nowFn();
		if (conversation.origin !== 'private') {
			if (this.historyChoice === 'save') {
				await this.#persistNow();
				return true;
			}
			// Title-only storage update under lock: no message text is
			// written while private, but the saved record follows.
			return this.#lockedTitleUpdate(id, {
				title,
				titleCustom: true,
				updatedAt: conversation.updatedAt
			});
		}
		return true;
	}

	/**
	 * Scoped deletion-failure copy: replaces the generic storage warning
	 * (which wrongly implies the record lives only in memory) with the
	 * accurate retained-on-disk message. Genuine save failures elsewhere
	 * keep their banner untouched.
	 */
	#failDeletion(message: string): void {
		const unverified = this.storageError === CHAT_HISTORY_UNVERIFIED_ERROR;
		this.storageError = null;
		this.storageConflict = unverified
			? `${message} The saved history could not be verified.`
			: message;
	}

	/**
	 * Delete one conversation (and its draft). Refused while busy. For a
	 * saved record the locked deletion runs first: on failure the record
	 * stays discoverable in the list and on disk, the failure is shown,
	 * and false is returned — a failed delete never pretends to have
	 * removed anything.
	 */
	async deleteConversation(id: string): Promise<boolean> {
		if (this.busy) return false;
		const conversation = this.conversations.find((item) => item.id === id);
		if (!conversation) return false;
		const wasSaved = conversation.origin !== 'private';
		if (wasSaved) {
			this.#localDeletedIds.add(id);
			const ok = await this.#lockedDelete([id], false);
			if (!ok) {
				this.#localDeletedIds.delete(id);
				this.#failDeletion(
					'Deletion did not occur — this conversation is still saved in this browser.'
				);
				return false;
			}
		}
		this.conversations = this.conversations.filter((item) => item.id !== id);
		this.#drafts.delete(id);
		if (this.#liveConversationId === id) {
			this.#serverConversationId = null;
			this.#liveConversationId = null;
		}
		if (this.activeId === id) this.#activateMostRecent();
		return true;
	}

	/**
	 * Clear the visible conversations in the current mode. Saved records
	 * loaded here are deleted from storage too (generation advance);
	 * saved records not loaded while private stay until “Delete saved
	 * history”. The other mode is untouched. Refused while busy.
	 */
	async clearConversations(): Promise<boolean> {
		if (this.busy) return false;
		const savedIds = this.conversations.filter((c) => c.origin !== 'private').map((c) => c.id);
		// In save mode the whole on-disk set resolves inside the lock at
		// acquisition time; while private, only the loaded saved records
		// named here are deleted (hidden records stay until Delete saved).
		const resolveAll = this.historyChoice === 'save';
		const preIds = resolveAll
			? [...savedIds, ...this.#diskSavedIds.filter((id) => !savedIds.includes(id))]
			: savedIds;
		for (const id of preIds) this.#localDeletedIds.add(id);
		const ok = await this.#lockedDelete(resolveAll ? 'ALL' : preIds, true);
		if (!ok) {
			for (const id of preIds) this.#localDeletedIds.delete(id);
			this.#failDeletion(
				'Clear did not occur — your saved conversations are still in this browser.'
			);
			return false;
		}
		this.#generation += 1;
		this.#serverConversationId = null;
		this.#liveConversationId = null;
		this.#drafts.clear();
		const fresh = this.#freshConversation();
		this.conversations = [fresh];
		this.activeId = fresh.id;
		this.draft = '';
		return true;
	}

	/**
	 * Explicitly delete every saved record for this mode from storage,
	 * without turning saving on. This is also the recovery path for a
	 * corrupt envelope: the user explicitly confirmed discarding it.
	 * Private conversations are untouched. Refused while busy or when
	 * coordination is unavailable (fail closed).
	 */
	async deleteSavedHistory(): Promise<boolean> {
		if (this.busy) return false;
		for (const id of this.#diskSavedIds) this.#localDeletedIds.add(id);
		// The entire saved set is resolved inside the lock at acquisition
		// time ('ALL'), so a record written by another tab just before
		// the lock is taken is included — never a stale pre-lock snapshot.
		const ok = await this.#lockedDelete('ALL', true);
		if (!ok) {
			for (const id of this.#diskSavedIds) this.#localDeletedIds.delete(id);
			this.#failDeletion('Deletion did not occur — saved history is still in this browser.');
			return false;
		}
		const activeWasSaved = this.activeConversation?.origin !== 'private';
		this.conversations = this.conversations.filter((c) => c.origin === 'private');
		if (activeWasSaved || !this.activeConversation) this.#activateMostRecent();
		return true;
	}

	/**
	 * Explicitly save one private conversation (per-record consent).
	 * Only in save mode; refused while busy.
	 */
	async promoteConversation(id: string): Promise<boolean> {
		if (this.busy || this.historyChoice !== 'save' || this.#coordinationFailed) return false;
		const conversation = this.conversations.find((item) => item.id === id);
		if (!conversation || conversation.origin !== 'private') return false;
		if (this.#localDeletedIds.has(id)) return false;
		conversation.origin = 'saved';
		await this.#persistNow();
		return true;
	}

	/**
	 * Record the user's before-saving choice for this mode (locked write
	 * synced to other tabs; advances the generation when the stored
	 * choice actually changes). First-ever `save` promotes this
	 * session's conversations; re-enabling after `ephemeral` never
	 * backfills private-origin conversations. Returns false when the
	 * choice could not be stored; choosing ephemeral still applies
	 * locally (the safe direction).
	 */
	async setHistoryChoice(choice: ChatHistoryChoice): Promise<boolean> {
		if (this.#coordinationFailed || !this.#locksManager) {
			this.#failCoordination();
			return false;
		}
		const storedBefore = loadHistoryChoice(this.mode, this.#storage);
		const previousStored = storedBefore ?? this.historyChoice;
		const ok = await this.#lockedChoice(choice);
		if (!ok) {
			if (choice === 'ephemeral') {
				// Fail closed locally without claiming a commit: remember
				// the stored value adoption must not revert us to.
				this.#failedChoiceBase = storedBefore;
				this.#applyChoiceTransition('ephemeral');
			}
			return false;
		}
		this.#failedChoiceBase = undefined;
		this.#applyChoiceTransition(choice);
		if (choice === 'save') {
			if (previousStored === null) {
				for (const conversation of this.conversations) conversation.origin = 'saved';
			}
			await this.#persistNow();
		} else {
			this.storageError = null;
		}
		return !this.#coordinationFailed;
	}

	/** Dismiss the storage problem banner (the next save re-checks). */
	dismissStorageError(): void {
		this.storageError = null;
	}

	/** Dismiss the cross-tab conflict banner. */
	dismissStorageConflict(): void {
		this.storageConflict = null;
	}

	/**
	 * Re-read this mode's stored history and choice (another tab saved
	 * changes). Read-only display sync: updates the base snapshot.
	 * While busy this queues a sync for settle time; locked writes
	 * still honour generation/choice before every write. Private
	 * conversations are preserved; saved ones not loaded while private
	 * stay hidden.
	 */
	syncFromStorage(): boolean {
		this.#adoptStoredChoice();
		if (this.busy) {
			this.#pendingSync = true;
			return false;
		}
		const loaded = loadHistory(this.mode, this.#storage);
		if (loaded.error !== null) {
			this.storageError = loaded.error;
			return false;
		}
		if (this.#fingerprint(loaded) === this.#lastSyncFingerprint) return true;
		const previousBaseIds = new SvelteSet(this.#baseRecords.keys());
		const previousGeneration = this.#baseGeneration;
		if (loaded.privacyRevision !== this.#basePrivacyRevision) {
			this.#quarantineChangedConversations(this.busy);
		}
		this.#setBase(loaded);
		this.#diskSavedIds = loaded.conversations.map((c) => c.id);
		this.diskSavedCount = loaded.conversations.length;
		const liveId = this.#liveConversationId;
		const privateConversations = this.conversations.filter((c) => c.origin === 'private');
		const privateIds = new SvelteSet(privateConversations.map((c) => c.id));
		let savedConversations = loaded.conversations
			.filter((c) => !this.#localDeletedIds.has(c.id) && !privateIds.has(c.id))
			.map((conversation) => {
				const chat = this.#asChatConversation(conversation);
				chat.restored = conversation.id !== liveId;
				return chat;
			});
		if (this.historyChoice !== 'save') {
			// While private, only already-loaded saved records stay
			// visible (refreshed); new on-disk records stay hidden.
			const previousSavedIds = new SvelteSet(
				this.conversations.filter((c) => c.origin !== 'private').map((c) => c.id)
			);
			savedConversations = savedConversations.filter((c) => previousSavedIds.has(c.id));
		}
		const active = this.activeConversation;
		const activeDeletedRemotely =
			active !== undefined &&
			active.origin !== 'private' &&
			previousBaseIds.has(active.id) &&
			!loaded.conversations.some((c) => c.id === active.id) &&
			loaded.generation !== previousGeneration &&
			!this.#localDeletedIds.has(active.id);
		this.conversations = [...savedConversations, ...privateConversations];
		if (activeDeletedRemotely && active) {
			this.#drafts.delete(active.id);
			this.storageConflict =
				'This conversation was deleted in another tab and has been removed here. Nothing was restored.';
			if (this.#liveConversationId === active.id) {
				this.#serverConversationId = null;
				this.#liveConversationId = null;
			}
			this.#activateMostRecent();
		} else if (!this.activeConversation) {
			this.#activateMostRecent();
		}
		this.#seedRetryFor(this.activeConversation);
		return true;
	}

	// -- locked write operations ----------------------------------------------

	/**
	 * Locked choice write as ONE atomic envelope update: choice +
	 * generation + privacyRevision commit in a single `setItem`, or not
	 * at all. A failed write therefore never leaves a committed choice
	 * key describing a transition whose revision never advanced — the
	 * exact hole that let a private→save roundtrip evade delayed-writer
	 * detection. Advances generation/privacyRevision only on a real
	 * change from a previously committed choice; a same-choice write
	 * merely embeds the choice into the envelope (legacy migration).
	 */
	async #lockedChoice(choice: ChatHistoryChoice): Promise<boolean> {
		const result = await this.#withLock(async () => {
			const loaded = loadHistory(this.mode, this.#storage);
			if (loaded.error) {
				this.storageError = CHAT_HISTORY_UNVERIFIED_ERROR;
				return false;
			}
			const previous = loaded.choice;
			const advancing = previous !== null && previous !== choice;
			const error = saveHistory(
				this.mode,
				loaded.conversations,
				this.#storage,
				loaded.generation + (advancing ? 1 : 0),
				loaded.privacyRevision + (advancing ? 1 : 0),
				choice
			);
			if (error !== null) {
				this.storageError = error;
				return false;
			}
			const after = loadHistory(this.mode, this.#storage);
			// Do not adopt the new privacy revision into base: the
			// mismatch is the durable signal that quarantines
			// provenance-uncertain conversations on next persist/sync.
			if (!after.error) this.#setBase(after, false);
			return true;
		});
		return result.ok && result.value;
	}

	/**
	 * Locked deletion: removes the given records (or all on-disk records
	 * when `forceWrite` with empty ids after a corrupt read) and
	 * advances the generation. `discardCorrupt` permits overwriting an
	 * unreadable envelope (explicit clear/delete-saved recovery only).
	 */
	async #lockedDelete(ids: readonly string[] | 'ALL', discardCorrupt: boolean): Promise<boolean> {
		const result = await this.#withLock(async () => {
			const loaded = loadHistory(this.mode, this.#storage);
			if (loaded.error && !discardCorrupt) {
				this.storageError = CHAT_HISTORY_UNVERIFIED_ERROR;
				return false;
			}
			const generation = (loaded.error ? this.#baseGeneration : loaded.generation) + 1;
			const privacyRevision = loaded.error ? this.#basePrivacyRevision : loaded.privacyRevision;
			// 'ALL' resolves the entire on-disk set now, at lock acquisition.
			const effectiveIds = ids === 'ALL' ? loaded.conversations.map((c) => c.id) : ids;
			const idSet = new SvelteSet(effectiveIds);
			const remaining = loaded.error ? [] : loaded.conversations.filter((c) => !idSet.has(c.id));
			const error = saveHistory(
				this.mode,
				remaining,
				this.#storage,
				generation,
				privacyRevision,
				loaded.error ? this.historyChoice : loaded.choice
			);
			this.storageError = error;
			if (error === null) {
				for (const id of effectiveIds) this.#localDeletedIds.delete(id);
				const after = loadHistory(this.mode, this.#storage);
				if (!after.error) {
					this.#setBase(after);
					this.#diskSavedIds = after.conversations.map((c) => c.id);
					this.diskSavedCount = after.conversations.length;
				}
			}
			return error === null;
		});
		return result.ok && result.value;
	}

	/** Locked title-only update of one stored record (no message text). */
	async #lockedTitleUpdate(
		id: string,
		patch: Pick<StoredConversation, 'title' | 'titleCustom' | 'updatedAt'>
	): Promise<boolean> {
		const result = await this.#withLock(async () => {
			const loaded = loadHistory(this.mode, this.#storage);
			if (loaded.error) {
				this.storageError = CHAT_HISTORY_UNVERIFIED_ERROR;
				return false;
			}
			if (!loaded.conversations.some((c) => c.id === id)) return false;
			const next = loaded.conversations.map((c) => (c.id === id ? { ...c, ...patch } : c));
			const error = saveHistory(
				this.mode,
				next,
				this.#storage,
				loaded.generation,
				loaded.privacyRevision,
				loaded.choice
			);
			this.storageError = error;
			if (error === null) {
				const after = loadHistory(this.mode, this.#storage);
				if (!after.error) this.#setBase(after);
			}
			return error === null;
		});
		return result.ok && result.value;
	}

	// -- sending and retry ---------------------------------------------------

	/**
	 * Send one user message and stream the assistant reply into the
	 * active conversation. Resolves when the turn settles. Returns
	 * false without sending when busy or the text is empty. Sending
	 * while private in a previously saved conversation — or in a
	 * restored server transcript — starts a new conversation first;
	 * the saved copy is left untouched.
	 */
	async send(rawText: string): Promise<boolean> {
		const text =
			this.engine === 'local' ? rawText.trim().slice(0, MAX_PROMPT_CHARS) : rawText.trim();
		if (text === '' || this.busy) return false;

		let conversation = this.activeConversation;
		if (!conversation) {
			this.#activateFresh();
			conversation = this.activeConversation;
			if (!conversation) return false;
		}
		const forkToFresh =
			conversation.messages.length > 0 &&
			((this.historyChoice !== 'save' && conversation.origin !== 'private') ||
				(this.engine === 'server' &&
					conversation.restored === true &&
					conversation.id !== this.#liveConversationId));
		if (forkToFresh) {
			this.#activateFresh();
			conversation = this.activeConversation;
			if (!conversation) return false;
		} else if (
			conversation.origin === 'saved' &&
			conversation.messages.length === 0 &&
			this.historyChoice !== 'save'
		) {
			conversation.origin = 'private';
		}

		const generation = this.#generation;
		const now = this.#nowFn();
		const firstMessage = conversation.messages.length === 0;
		conversation.messages = [
			...conversation.messages,
			{ id: `m-${this.#turnIdFn()}`, role: 'user', text, status: 'done', createdAt: now },
			{
				id: `m-${this.#turnIdFn()}`,
				role: 'assistant',
				text: '',
				status: 'streaming',
				createdAt: now
			}
		];
		const assistantId = conversation.messages[conversation.messages.length - 1]?.id ?? '';
		conversation.messages = trimMessages(conversation.messages);
		if (firstMessage && conversation.titleCustom !== true) {
			conversation.title = deriveConversationTitle(text);
		}
		conversation.updatedAt = now;
		conversation.attachedLive = true;
		conversation.restored = false;
		this.#liveConversationId = conversation.id;
		conversation.retry = null;
		conversation.bannerError = undefined;
		this.#streamingUserText = text;
		this.setDraft('');
		this.busy = true;
		// Queue the initial persist but start the turn immediately: the
		// runner must be reachable by stop() without an async gap. The
		// settle persist (awaited in the runner) lands the final state,
		// and a remote deletion detected by the queued write aborts via
		// the generation bump in #handleRemoteDeletion.
		void this.#persistNow();
		if (generation !== this.#generation) return true; // remotely deleted

		const outcome =
			this.engine === 'local'
				? await this.#runLocalTurn(text, assistantId, generation)
				: await this.#runServerTurn(text, assistantId, generation);
		this.#settleTurn(generation, outcome);
		return true;
	}

	/**
	 * Re-run the active conversation's last failed/stopped turn, by
	 * explicit user action only — scoped to that conversation's own
	 * prompt/placeholder. Always a single attempt with a fresh turn
	 * id — never an automatic retry.
	 */
	retryLast(): boolean {
		if (this.busy) return false;
		const conversation = this.activeConversation;
		if (!conversation) return false;
		this.#seedRetryFor(conversation);
		const retry = conversation.retry;
		if (!retry) return false;
		const { userText, assistantId } = retry;
		if (
			this.engine === 'server' &&
			conversation.restored === true &&
			conversation.messages.length > 0
		) {
			void this.send(userText);
			return true;
		}
		if (assistantId !== null) {
			const message = conversation.messages.find((item) => item.id === assistantId);
			if (!message || message.role !== 'assistant') {
				conversation.retry = null;
				return false;
			}
		}
		conversation.bannerError = undefined;
		conversation.retry = null;
		this.#streamingUserText = userText;
		let reusedId = assistantId ?? '';
		if (assistantId !== null) {
			const message = conversation.messages.find((item) => item.id === assistantId);
			if (!message) return false;
			message.text = '';
			message.status = 'streaming';
			delete message.errorText;
			delete message.truncated;
		} else {
			reusedId = `m-${this.#turnIdFn()}`;
			conversation.messages = [
				...conversation.messages,
				{
					id: reusedId,
					role: 'assistant',
					text: '',
					status: 'streaming',
					createdAt: this.#nowFn()
				}
			];
			conversation.updatedAt = this.#nowFn();
		}
		const generation = this.#generation;
		this.busy = true;
		void (async () => {
			void this.#persistNow();
			if (generation !== this.#generation) return;
			const outcome =
				this.engine === 'local'
					? await this.#runLocalTurn(userText, reusedId, generation)
					: await this.#runServerTurn(userText, reusedId, generation);
			this.#settleTurn(generation, outcome);
		})();
		return true;
	}

	/**
	 * Abort the in-flight turn, if any. The partial reply stays, marked
	 * stopped, with retry state on its own conversation.
	 */
	stop(): void {
		this.#abortController?.abort();
		if (this.#localTimer !== null) {
			this.#clearLocalTimer();
			for (const conversation of this.conversations) {
				const streaming = conversation.messages.find(
					(message) => message.status === 'streaming' && message.role === 'assistant'
				);
				if (streaming) {
					streaming.status = 'cancelled';
					conversation.retry = {
						userText: this.#streamingUserText,
						assistantId: streaming.id
					};
				}
			}
			const finish = this.#localFinish;
			this.#localFinish = null;
			void this.#persistNow().then(() => finish?.('cancelled'));
		}
	}

	/**
	 * Start a new conversation (legacy name): abort any in-flight turn
	 * and show a fresh empty conversation. Saved history is kept.
	 */
	newChat(): void {
		this.#generation += 1;
		this.stop();
		this.#abortController = null;
		this.#clearLocalTimer();
		this.#serverConversationId = null;
		this.#liveConversationId = null;
		this.busy = false;
		this.#activateFresh();
	}

	/** Settle bookkeeping shared by send/retry paths. */
	#settleTurn(generation: number, outcome: ChatTurnOutcome): void {
		if (generation !== this.#generation) return;
		this.busy = false;
		if (outcome !== 'ok') this.#onTurnFinished?.(outcome);
		if (this.#pendingSync) {
			this.#pendingSync = false;
			this.syncFromStorage();
		}
	}

	// -- internals ---------------------------------------------------------

	#freshConversation(): ChatConversation {
		const now = this.#nowFn();
		return {
			id: `c-${this.#turnIdFn()}`,
			title: 'New chat',
			mode: this.mode,
			createdAt: now,
			updatedAt: now,
			messages: [],
			attachedLive: false,
			restored: false,
			origin: this.historyChoice === 'save' ? 'saved' : 'private',
			retry: null
		};
	}

	#asChatConversation(stored: StoredConversation): ChatConversation {
		return {
			...stored,
			messages: stored.messages.map((m) => ({ ...m })),
			attachedLive: false,
			restored: true,
			origin: 'saved'
		};
	}

	#activateFresh(): void {
		const fresh = this.#freshConversation();
		this.conversations = [fresh, ...this.conversations];
		this.activeId = fresh.id;
		this.#serverConversationId = null;
		this.#liveConversationId = null;
		this.draft = '';
		this.#drafts.set(fresh.id, '');
	}

	#activateMostRecent(): void {
		const next = this.#mostRecent();
		if (next) {
			this.activeId = next.id;
			this.#seedRetryFor(next);
			this.draft = this.#drafts.get(next.id) ?? '';
		} else {
			const fresh = this.#freshConversation();
			this.conversations = [...this.conversations, fresh];
			this.activeId = fresh.id;
			this.draft = '';
		}
	}

	#mostRecent(): ChatConversation | undefined {
		return [...this.conversations].sort((a, b) => b.updatedAt - a.updatedAt)[0];
	}

	/**
	 * Reconstruct a conversation's retry state from its own last
	 * retryable assistant turn (error/cancelled/interrupted), if it has
	 * none recorded. Never crosses conversations.
	 */
	#seedRetryFor(conversation: ChatConversation | undefined): void {
		if (!conversation || conversation.retry !== undefined) return;
		const messages = conversation.messages;
		const lastAssistant = [...messages].reverse().find((m) => m.role === 'assistant');
		if (
			!lastAssistant ||
			(lastAssistant.status !== 'error' &&
				lastAssistant.status !== 'cancelled' &&
				lastAssistant.status !== 'interrupted')
		) {
			conversation.retry = null;
			return;
		}
		const index = messages.findIndex((m) => m.id === lastAssistant.id);
		const prompt = [...messages.slice(0, index)].reverse().find((m) => m.role === 'user');
		conversation.retry = prompt ? { userText: prompt.text, assistantId: lastAssistant.id } : null;
	}

	#updateMessage(conversationId: string, id: string, patch: Partial<ChatMessage>): void {
		const conversation = this.conversations.find((item) => item.id === conversationId);
		if (!conversation) return;
		const index = conversation.messages.findIndex((message) => message.id === id);
		if (index === -1) return;
		conversation.messages[index] = {
			...conversation.messages[index],
			...patch
		};
		conversation.updatedAt = this.#nowFn();
	}

	#findMessageIn(conversationId: string, id: string): ChatMessage | undefined {
		return this.conversations
			.find((item) => item.id === conversationId)
			?.messages.find((message) => message.id === id);
	}

	#setRetry(conversationId: string, retry: ChatRetryState | null): void {
		const conversation = this.conversations.find((item) => item.id === conversationId);
		if (conversation) conversation.retry = retry;
	}

	/**
	 * The active conversation was deleted in another tab: stop its
	 * stream, discard it locally, and show a visible conflict. Nothing
	 * is written back for it (the advanced generation already on disk
	 * wins; this tab's next locked write re-merges without it).
	 */
	#handleRemoteDeletion(conversationId: string, streaming: boolean): void {
		this.#generation += 1;
		this.#abortController?.abort();
		this.#abortController = null;
		this.#clearLocalTimer();
		this.conversations = this.conversations.filter((c) => c.id !== conversationId);
		this.#drafts.delete(conversationId);
		if (this.#liveConversationId === conversationId) {
			this.#serverConversationId = null;
			this.#liveConversationId = null;
		}
		this.busy = false;
		this.#pendingSync = false;
		this.storageConflict = streaming
			? 'This conversation was deleted in another tab. The in-progress reply was stopped and discarded — nothing was restored.'
			: 'This conversation was deleted in another tab and has been removed here. Nothing was restored.';
		if (!this.activeConversation) this.#activateMostRecent();
		this.#refreshDiskProbe();
		const finish = this.#localFinish;
		this.#localFinish = null;
		finish?.('cancelled');
	}

	#toStored(conversation: ChatConversation): StoredConversation {
		return {
			id: conversation.id,
			title: conversation.title,
			...(conversation.titleCustom === true ? { titleCustom: true } : {}),
			mode: this.mode,
			createdAt: conversation.createdAt,
			updatedAt: conversation.updatedAt,
			messages: conversation.messages.map((message): StoredChatMessage => {
				const truncated =
					message.truncated === true ||
					Array.from(message.text).length > CHAT_HISTORY_LIMITS.maxMessageChars;
				return {
					id: message.id,
					role: message.role,
					text: message.text,
					status: message.status === 'streaming' ? 'interrupted' : message.status,
					...(message.status === 'error' && message.errorText
						? { errorText: message.errorText }
						: {}),
					...(truncated ? { truncated: true } : {}),
					createdAt: message.createdAt
				};
			})
		};
	}

	/**
	 * Queue a locked normal persist. Tasks run serially in this tab
	 * (chain) and exclusively across tabs (Web Lock). Each task
	 * snapshots memory at execution time, so coalescing is inherent.
	 */
	#persistNow(): Promise<void> {
		if (this.#coordinationFailed) return Promise.resolve();
		if (this.historyChoice !== 'save') return Promise.resolve();
		this.#pendingPersists += 1;
		const task = this.#writeChain.then(() => this.#persistLocked());
		const tracked = task.finally(() => {
			this.#pendingPersists -= 1;
		});
		this.#writeChain = tracked.then(
			() => undefined,
			() => undefined
		);
		return tracked;
	}

	/**
	 * Locked normal persist: adopt the stored choice, fail closed on a
	 * corrupt envelope, three-way merge (base snapshot vs current
	 * storage vs memory) at the current generation — records deleted
	 * since the base snapshot are never resurrected — and write.
	 */
	async #persistLocked(): Promise<void> {
		const activeIdAtStart = this.activeId;
		const result = await this.#withLock(async () => {
			const loaded = loadHistory(this.mode, this.#storage);
			if (loaded.error) {
				this.storageError = CHAT_HISTORY_UNVERIFIED_ERROR;
				return 'corrupt';
			}
			// The envelope choice is authoritative (legacy keys only
			// migrate into it); adopt it through the unified transition,
			// unless it is still the value a failed local ephemeral
			// commit failed against (fail-closed override above).
			if (loaded.choice && this.#shouldAdoptChoice(loaded.choice)) {
				this.#applyChoiceTransition(loaded.choice);
			}
			if (this.historyChoice !== 'save') return 'choice';
			// Durable privacy revision moved since our base snapshot
			// (including a private→save roundtrip while a writer was
			// delayed): locally changed conversations have uncertain
			// provenance and fail closed to private until promoted.
			if (loaded.privacyRevision !== this.#basePrivacyRevision) {
				this.#quarantineChangedConversations(this.busy);
			}
			const currentById = new SvelteMap(loaded.conversations.map((c) => [c.id, c] as const));
			const active = this.activeConversation;
			if (
				active &&
				active.origin !== 'private' &&
				this.#baseRecords.has(active.id) &&
				!currentById.has(active.id) &&
				loaded.generation !== this.#baseGeneration &&
				!this.#localDeletedIds.has(active.id)
			) {
				return 'remote-deleted';
			}
			const resultMap = new SvelteMap<string, StoredConversation>();
			for (const c of loaded.conversations) {
				if (!this.#localDeletedIds.has(c.id)) resultMap.set(c.id, c);
			}
			const nextConversations: ChatConversation[] = [];
			for (const conversation of this.conversations) {
				if (conversation.origin === 'private') {
					nextConversations.push(conversation);
					continue;
				}
				if (this.#localDeletedIds.has(conversation.id)) continue;
				const current = currentById.get(conversation.id);
				if (this.#baseRecords.has(conversation.id) && !current) {
					continue; // deleted remotely since base snapshot
				}
				if (current && current.updatedAt > conversation.updatedAt) {
					resultMap.set(conversation.id, current);
					nextConversations.push(
						conversation.id === this.activeId ? conversation : this.#asChatConversation(current)
					);
				} else {
					resultMap.set(conversation.id, this.#toStored(conversation));
					nextConversations.push(conversation);
				}
			}
			for (const c of loaded.conversations) {
				if (this.#localDeletedIds.has(c.id)) continue;
				if (!nextConversations.some((x) => x.id === c.id)) {
					nextConversations.push(this.#asChatConversation(c));
				}
			}
			const error = saveHistory(
				this.mode,
				[...resultMap.values()],
				this.#storage,
				loaded.generation,
				loaded.privacyRevision,
				loaded.choice
			);
			this.storageError = error;
			this.conversations = nextConversations;
			if (!this.activeConversation) this.#activateMostRecent();
			if (error === null) this.#refreshDiskProbe();
			return 'ok';
		});
		if (result.ok && result.value === 'remote-deleted' && activeIdAtStart) {
			this.#handleRemoteDeletion(activeIdAtStart, this.busy);
		}
	}

	/** During-stream persist, throttled so deltas do not rewrite storage constantly. */
	#persistSoon(): void {
		if (this.historyChoice !== 'save') return;
		const now = this.#nowFn();
		if (now - this.#lastPersistAt < PERSIST_THROTTLE_MS) return;
		this.#lastPersistAt = now;
		void this.#persistNow();
	}

	#clearLocalTimer(): void {
		if (this.#localTimer !== null) {
			clearInterval(this.#localTimer);
			this.#localTimer = null;
		}
	}

	async #runServerTurn(
		text: string,
		assistantId: string,
		generation: number
	): Promise<ChatTurnOutcome> {
		const conversationIdAtStart = this.activeId ?? '';
		const turnId = this.#turnIdFn();
		const controller = new AbortController();
		this.#abortController = controller;
		const live = () => generation === this.#generation;

		try {
			await streamChatTurn({
				text,
				conversationId: this.#serverConversationId,
				turnId,
				signal: controller.signal,
				fetchFn: this.#fetchFn,
				onConversation: (id) => {
					if (live()) this.#serverConversationId = id;
				},
				onDelta: (delta) => {
					if (!live()) return;
					const current = this.#findMessageIn(conversationIdAtStart, assistantId);
					if (current) {
						this.#updateMessage(conversationIdAtStart, assistantId, {
							text: current.text + delta
						});
						this.#persistSoon();
					}
				}
			});
			if (live()) {
				this.#updateMessage(conversationIdAtStart, assistantId, { status: 'done' });
				this.#setRetry(conversationIdAtStart, null);
				await this.#persistNow();
			}
			return 'ok';
		} catch (error) {
			if (!live()) return 'cancelled';
			if (isAbortError(error)) {
				this.#updateMessage(conversationIdAtStart, assistantId, { status: 'cancelled' });
				this.#setRetry(conversationIdAtStart, { userText: text, assistantId });
				await this.#persistNow();
				return 'cancelled';
			}
			if (error instanceof ChatApiError && error.inStream) {
				this.#updateMessage(conversationIdAtStart, assistantId, {
					status: 'error',
					errorText: error.message
				});
				this.#setRetry(conversationIdAtStart, { userText: text, assistantId });
				await this.#persistNow();
				return 'error';
			}
			if (error instanceof ChatApiError) {
				// Rejected before streaming: drop the placeholder reply and
				// show the server's message as a banner on its own
				// conversation. The user message stays; retry reuses it.
				const conversation = this.conversations.find((item) => item.id === conversationIdAtStart);
				if (conversation) {
					conversation.messages = conversation.messages.filter(
						(message) => message.id !== assistantId
					);
					conversation.bannerError = error.message;
				}
				this.#setRetry(conversationIdAtStart, { userText: text, assistantId: null });
				await this.#persistNow();
				return 'error';
			}
			this.#updateMessage(conversationIdAtStart, assistantId, {
				status: 'error',
				errorText: 'Something went wrong. Please try again.'
			});
			this.#setRetry(conversationIdAtStart, { userText: text, assistantId });
			await this.#persistNow();
			return 'error';
		} finally {
			if (this.#abortController === controller) this.#abortController = null;
		}
	}

	#runLocalTurn(text: string, assistantId: string, generation: number): Promise<ChatTurnOutcome> {
		const conversationIdAtStart = this.activeId ?? '';
		let answer: LocalAnswer;
		try {
			answer = this.#buildLocalAnswerFn(text);
		} catch {
			// Never echo the prompt or the underlying failure.
			return (async () => {
				if (generation === this.#generation) {
					this.#updateMessage(conversationIdAtStart, assistantId, {
						status: 'error',
						errorText:
							'This answer could not be prepared locally. Nothing was sent anywhere — try again.'
					});
					this.#setRetry(conversationIdAtStart, { userText: text, assistantId });
					await this.#persistNow();
				}
				return 'error' as ChatTurnOutcome;
			})();
		}
		const chunks = chunkWords(answer.body, this.#localWordsPerTick);
		if (chunks.length === 0) {
			return (async () => {
				if (generation === this.#generation) {
					this.#updateMessage(conversationIdAtStart, assistantId, {
						text: localAnswerText(answer),
						status: 'done'
					});
					this.#setRetry(conversationIdAtStart, null);
					await this.#persistNow();
				}
				return 'ok' as ChatTurnOutcome;
			})();
		}
		return new Promise<ChatTurnOutcome>((resolve) => {
			this.#localFinish = resolve;
			let index = 0;
			this.#localTimer = setInterval(() => {
				if (generation !== this.#generation) {
					this.#clearLocalTimer();
					this.#localFinish = null;
					resolve('cancelled');
					return;
				}
				const current = this.#findMessageIn(conversationIdAtStart, assistantId);
				if (!current || current.status !== 'streaming') {
					this.#clearLocalTimer();
					this.#localFinish = null;
					resolve('cancelled');
					return;
				}
				this.#updateMessage(conversationIdAtStart, assistantId, {
					text: current.text + (chunks[index] ?? '')
				});
				index += 1;
				this.#persistSoon();
				if (generation !== this.#generation) return; // remotely deleted
				if (index >= chunks.length) {
					this.#clearLocalTimer();
					this.#localFinish = null;
					void (async () => {
						this.#updateMessage(conversationIdAtStart, assistantId, {
							text: localAnswerText(answer),
							status: 'done'
						});
						this.#setRetry(conversationIdAtStart, null);
						await this.#persistNow();
						resolve('ok');
					})();
				}
			}, this.#localIntervalMs);
		});
	}
}
