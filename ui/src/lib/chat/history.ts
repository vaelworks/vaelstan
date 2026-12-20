/**
 * Versioned, bounded browser-local chat history.
 *
 * One localStorage key per backend mode (`server` transcripts and `local`
 * demo conversations never mix), behind an explicit per-mode choice: the
 * caller must ask the user *before* the first write (see
 * {@link loadHistoryChoice}). Nothing here is written until that choice is
 * `save`; `ephemeral` keeps the whole conversation in memory only.
 *
 * Persisted JSON is a trust boundary on reload: every field is validated
 * or dropped (unknown roles/statuses, non-string text, oversized values),
 * a message still marked `streaming` comes back as `interrupted`, and an
 * unknown envelope version is refused rather than guessed at. Only local
 * conversation/message ids, timestamps, titles, and message text/status
 * are stored — never server conversation ids, turn ids, provider data, or
 * credentials. Reads and writes never throw; failures come back as a safe
 * error string the UI can show while the in-memory conversation continues.
 *
 * Bounds (enforced on save and load):
 * - {@link CHAT_HISTORY_LIMITS.maxConversations} conversations per mode,
 *   oldest (least recently updated) dropped first;
 * - {@link CHAT_HISTORY_LIMITS.maxMessagesPerConversation} messages per
 *   conversation, oldest user+assistant pairs dropped first;
 * - {@link CHAT_HISTORY_LIMITS.maxMessageChars} characters per message
 *   (code points; a truncated message is marked `truncated`);
 * - {@link CHAT_HISTORY_LIMITS.maxStoredBytes} serialized bytes per mode.
 *
 * Concurrency: every write must run inside the per-mode Web Lock (see
 * the controller) as one read-check-write against a monotonically
 * increasing per-mode `generation`. The generation advances on
 * deletion, clear, and privacy-choice changes — never on ordinary
 * appends — so a stale writer detects that it changed, re-merges
 * against current storage (three-way against the snapshot it last
 * synced), and can never resurrect records deleted since its snapshot,
 * however many deletions happened in between (no capped tombstone list
 * to overflow). A companion `privacyRevision` advances on every choice
 * change too, so even a private→save roundtrip that lands while a
 * writer is delayed is detectable: locally changed conversations with
 * uncertain provenance are quarantined to private until explicitly
 * promoted. The choice is persisted **inside the same envelope** as
 * generation + privacyRevision, so a privacy transition and its
 * revision commit in one atomic locked write — a failed envelope write
 * commits neither, and no separate choice key can claim a transition
 * that never durably happened. Legacy per-mode/shared choice keys are
 * read-only migration fallbacks when the envelope has no choice yet.
 * Legacy v1 envelopes
 * (with `deletedIds` tombstones) are still read and migrated on the
 * next v2 write; tabs running older builds do not participate in
 * generations and must be reloaded. The storage key suffix stays `v1`
 * across envelope versions so existing records are preserved in place.
 *
 * Loading rejects oversized raw values before parsing, validates the
 * envelope mode, and bounds collection traversal — persisted JSON is a
 * trust boundary, so a same-origin hostile value gets bounded work. A
 * corrupt or unreadable envelope fails closed in the controller: no
 * write is trusted or overwritten until the user explicitly deletes
 * the saved history.
 */

/** Backend mode a history belongs to. Histories never cross modes. */
export type ChatHistoryMode = 'server' | 'local';
/** The user's answer to the before-saving notice, per mode. */
export type ChatHistoryChoice = 'save' | 'ephemeral';
/** Lifecycle of a persisted message. `streaming` is never persisted. */
export type StoredMessageStatus = 'done' | 'error' | 'cancelled' | 'interrupted';

/** One persisted message, rendered as plain text only. */
export interface StoredChatMessage {
	id: string;
	role: 'user' | 'assistant';
	text: string;
	status: StoredMessageStatus;
	/** Safe failure text for `error` messages; never echoes internals. */
	errorText?: string;
	/** True when the saved text was cut at the per-message character cap. */
	truncated?: boolean;
	/** Epoch milliseconds when the message was appended. */
	createdAt: number;
}

/** One persisted conversation in one mode. */
export interface StoredConversation {
	id: string;
	title: string;
	/** True when the user renamed it (auto titles stop following prompts). */
	titleCustom?: boolean;
	mode: ChatHistoryMode;
	createdAt: number;
	updatedAt: number;
	messages: StoredChatMessage[];
	/**
	 * Runtime-only: true while this conversation owns the live in-memory
	 * server session. Never persisted (the server id itself is not stored).
	 */
	attachedLive?: boolean;
	/**
	 * Runtime-only: true when this copy was loaded from storage in this page
	 * session and has not been continued yet. Never persisted.
	 */
	restored?: boolean;
}

/** Exact retention limits enforced by this module. */
export const CHAT_HISTORY_LIMITS = {
	maxConversations: 20,
	maxMessagesPerConversation: 100,
	maxMessageChars: 8000,
	maxStoredBytes: 512 * 1024,
	maxTitleChars: 80
} as const;

/** Raw stored values longer than this are rejected before parsing. */
export const CHAT_HISTORY_MAX_RAW_CHARS = CHAT_HISTORY_LIMITS.maxStoredBytes;
/** Collection traversal bounds when reading untrusted stored values. */
const MAX_RAW_CONVERSATIONS = 100;
const MAX_RAW_MESSAGES = 400;
const MAX_RAW_DELETED_IDS = 400;

/** Envelope version written to storage. v1 is read for migration. */
export const CHAT_HISTORY_VERSION = 2;

/** Human-readable problem when history cannot be read or saved. */
export const CHAT_HISTORY_STORAGE_ERROR =
	'Chat history could not be saved in this browser. This conversation stays in memory until you reload.';

/** Common prefix of both per-mode history keys (cross-tab sync checks it). */
export const CHAT_HISTORY_STORAGE_KEY_PREFIX = 'vaelstan:sample-workspace:chat-history:';

function historyKey(mode: ChatHistoryMode): string {
	// Storage-key suffix is deliberately independent of the envelope
	// version, so v1 records migrate in place to v2 envelopes.
	return `${CHAT_HISTORY_STORAGE_KEY_PREFIX}${mode}:v1`;
}

/**
 * Choice keys are independent per mode, so a per-mode lock never guards
 * a shared read-modify-write. The legacy shared key is read-only
 * migration input; new writes go only to the per-mode key.
 */
export const CHAT_HISTORY_CHOICE_KEY_PREFIX = 'vaelstan:sample-workspace:chat-history-choice:';
/** Legacy shared choice key (read-only migration fallback). */
export const CHAT_HISTORY_CHOICE_KEY = 'vaelstan:sample-workspace:chat-history-choice:v1';
const LEGACY_CHOICE_KEY = CHAT_HISTORY_CHOICE_KEY;

/** Storage key for one mode's save/private choice. */
export function chatHistoryChoiceStorageKey(mode: ChatHistoryMode): string {
	return `${CHAT_HISTORY_CHOICE_KEY_PREFIX}${mode}:v1`;
}

/** The storage surface history needs (real `localStorage` or a test double). */
export type ChatHistoryStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

function defaultStorage(): ChatHistoryStorage | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

/** Drop the oldest messages until within the cap, removing whole pairs first. */
export function trimMessages<T extends { role: string }>(
	messages: readonly T[],
	max: number = CHAT_HISTORY_LIMITS.maxMessagesPerConversation
): T[] {
	const trimmed = [...messages];
	while (trimmed.length > max) {
		const [first, second] = trimmed;
		if (first && second && first.role === 'user' && second.role === 'assistant') {
			trimmed.splice(0, 2);
		} else {
			trimmed.splice(0, 1);
		}
	}
	return trimmed;
}

/** Auto-title from the first prompt: whitespace collapsed, capped. */
export function deriveConversationTitle(text: string): string {
	const collapsed = text.trim().replace(/\s+/g, ' ');
	if (collapsed === '') return 'New chat';
	const budget = 60;
	if (collapsed.length <= budget) return collapsed;
	return `${collapsed.slice(0, budget - 1).trimEnd()}…`;
}

const MESSAGE_STATUSES = new Set<string>([
	'done',
	'error',
	'cancelled',
	'interrupted',
	'streaming'
]);

function sanitizeMessage(value: unknown): StoredChatMessage | null {
	if (value === null || typeof value !== 'object' || Array.isArray(value)) return null;
	const record = value as Record<string, unknown>;
	if (typeof record.id !== 'string' || record.id === '' || record.id.length > 128) return null;
	if (record.role !== 'user' && record.role !== 'assistant') return null;
	if (typeof record.text !== 'string') return null;
	if (typeof record.status !== 'string' || !MESSAGE_STATUSES.has(record.status)) return null;
	// Slice by code point so a multi-unit character is never split in half.
	const codePoints = Array.from(record.text);
	const wasTruncated =
		codePoints.length > CHAT_HISTORY_LIMITS.maxMessageChars || record.truncated === true;
	const message: StoredChatMessage = {
		id: record.id,
		role: record.role,
		// A stream still in flight when the page went away reloads as interrupted.
		status: record.status === 'streaming' ? 'interrupted' : (record.status as StoredMessageStatus),
		text: codePoints.slice(0, CHAT_HISTORY_LIMITS.maxMessageChars).join(''),
		...(wasTruncated ? { truncated: true } : {}),
		createdAt:
			typeof record.createdAt === 'number' &&
			Number.isFinite(record.createdAt) &&
			record.createdAt >= 0
				? record.createdAt
				: 0
	};
	if (
		message.status === 'error' &&
		typeof record.errorText === 'string' &&
		record.errorText !== ''
	) {
		message.errorText = record.errorText.slice(0, 500);
	}
	return message;
}

function sanitizeConversation(value: unknown, mode: ChatHistoryMode): StoredConversation | null {
	if (value === null || typeof value !== 'object' || Array.isArray(value)) return null;
	const record = value as Record<string, unknown>;
	if (typeof record.id !== 'string' || record.id === '' || record.id.length > 128) return null;
	if (!Array.isArray(record.messages)) return null;
	const messages = trimMessages(
		record.messages
			.slice(0, MAX_RAW_MESSAGES)
			.map((item) => sanitizeMessage(item))
			.filter((item): item is StoredChatMessage => item !== null)
	);
	if (messages.length === 0) return null;
	const createdAt =
		typeof record.createdAt === 'number' &&
		Number.isFinite(record.createdAt) &&
		record.createdAt >= 0
			? record.createdAt
			: (messages[0]?.createdAt ?? 0);
	const updatedAt =
		typeof record.updatedAt === 'number' &&
		Number.isFinite(record.updatedAt) &&
		record.updatedAt >= createdAt
			? record.updatedAt
			: (messages[messages.length - 1]?.createdAt ?? createdAt);
	const title =
		typeof record.title === 'string' && record.title.trim() !== ''
			? record.title.trim().slice(0, CHAT_HISTORY_LIMITS.maxTitleChars)
			: 'New chat';
	return {
		id: record.id,
		title,
		...(record.titleCustom === true ? { titleCustom: true } : {}),
		mode,
		createdAt,
		updatedAt,
		messages
	};
}

export interface LoadHistoryResult {
	conversations: StoredConversation[];
	/** Monotonic per-mode generation (0 for absent/legacy v1 envelopes). */
	generation: number;
	/** Privacy-choice revision (0 for absent/legacy v1 envelopes). */
	privacyRevision: number;
	/**
	 * Effective choice: the envelope's authoritative `choice` when it
	 * carries one, otherwise the legacy per-mode/shared key migration
	 * fallback, otherwise null (undecided).
	 */
	choice: ChatHistoryChoice | null;
	/**
	 * Legacy v1 tombstone ids, applied as a filter on load. Always empty
	 * for v2 envelopes; generation-based merges supersede tombstones.
	 */
	deletedIds: string[];
	error: string | null;
}

function sanitizeDeletedIds(value: unknown): string[] {
	if (!Array.isArray(value)) return [];
	return value
		.slice(0, MAX_RAW_DELETED_IDS)
		.filter((item): item is string => typeof item === 'string' && item !== '' && item.length <= 128)
		.slice(-200);
}

function sanitizeGeneration(value: unknown): number | null {
	return typeof value === 'number' && Number.isInteger(value) && value >= 0 ? value : null;
}

function validChoice(value: unknown): ChatHistoryChoice | null {
	return value === 'save' || value === 'ephemeral' ? value : null;
}

/**
 * Legacy choice keys (per-mode, then shared), read-only migration input.
 * Never throws; corrupt values resolve to null (undecided).
 */
function readLegacyChoice(
	mode: ChatHistoryMode,
	storage: ChatHistoryStorage
): ChatHistoryChoice | null {
	try {
		const perMode = storage.getItem(chatHistoryChoiceStorageKey(mode));
		if (perMode !== null) return validChoice(perMode);
		const legacy = storage.getItem(LEGACY_CHOICE_KEY);
		if (legacy === null) return null;
		const parsed = JSON.parse(legacy) as Record<string, unknown>;
		return validChoice(parsed[mode]);
	} catch {
		return null;
	}
}

/** Read one mode's history. Never throws; corrupt data yields an error. */
export function loadHistory(
	mode: ChatHistoryMode,
	storage: ChatHistoryStorage | null = defaultStorage()
): LoadHistoryResult {
	const emptyError: LoadHistoryResult = {
		conversations: [],
		generation: 0,
		privacyRevision: 0,
		choice: null,
		deletedIds: [],
		error: CHAT_HISTORY_STORAGE_ERROR
	};
	if (storage === null) return emptyError;
	try {
		const raw = storage.getItem(historyKey(mode));
		if (raw === null)
			return {
				conversations: [],
				generation: 0,
				privacyRevision: 0,
				choice: readLegacyChoice(mode, storage),
				deletedIds: [],
				error: null
			};
		// Reject oversized values before parsing (bounded work on untrusted data).
		if (raw.length > CHAT_HISTORY_MAX_RAW_CHARS) return emptyError;
		let parsed: unknown;
		try {
			parsed = JSON.parse(raw);
		} catch {
			return emptyError;
		}
		if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
			return emptyError;
		}
		const envelope = parsed as Record<string, unknown>;
		if (envelope.mode !== mode || !Array.isArray(envelope.conversations)) {
			return emptyError;
		}
		let generation = 0;
		let privacyRevision = 0;
		let choice: ChatHistoryChoice | null = readLegacyChoice(mode, storage);
		let deletedIds: string[] = [];
		if (envelope.version === 2) {
			const parsedGeneration = sanitizeGeneration(envelope.generation);
			if (parsedGeneration === null) return emptyError;
			generation = parsedGeneration;
			if (envelope.privacyRevision !== undefined) {
				const parsedPrivacy = sanitizeGeneration(envelope.privacyRevision);
				if (parsedPrivacy === null) return emptyError;
				privacyRevision = parsedPrivacy;
			}
			if (envelope.choice !== undefined && envelope.choice !== null) {
				const parsedChoice = validChoice(envelope.choice);
				if (parsedChoice === null) return emptyError;
				choice = parsedChoice;
			}
		} else if (envelope.version === 1) {
			// Legacy: generation starts at 0; tombstones still filter.
			deletedIds = sanitizeDeletedIds(envelope.deletedIds);
		} else {
			return emptyError;
		}
		const tombstoned = new Set(deletedIds);
		const conversations = envelope.conversations
			.slice(0, MAX_RAW_CONVERSATIONS)
			.map((item) => sanitizeConversation(item, mode))
			.filter((item): item is StoredConversation => item !== null && !tombstoned.has(item.id))
			.sort((a, b) => b.updatedAt - a.updatedAt)
			.slice(0, CHAT_HISTORY_LIMITS.maxConversations);
		return { conversations, generation, privacyRevision, choice, deletedIds, error: null };
	} catch {
		return emptyError;
	}
}

function serializedBytes(json: string): number {
	try {
		return new TextEncoder().encode(json).length;
	} catch {
		return json.length * 2;
	}
}

/**
 * Persist one mode's conversations within every bound at the given
 * generation (callers must hold the per-mode lock and pass the
 * generation they just read, or generation+1 for deletion/privacy
 * advances). Conversations with no messages are not stored. Returns
 * null on success or a safe error string; the in-memory state is the
 * caller's to keep either way.
 */
export function saveHistory(
	mode: ChatHistoryMode,
	conversations: readonly StoredConversation[],
	storage: ChatHistoryStorage | null = defaultStorage(),
	generation = 0,
	privacyRevision = 0,
	choice: ChatHistoryChoice | null = null
): string | null {
	if (storage === null) return CHAT_HISTORY_STORAGE_ERROR;
	try {
		const gen = sanitizeGeneration(generation) ?? 0;
		const privacy = sanitizeGeneration(privacyRevision) ?? 0;
		let kept = conversations
			.map((item) => sanitizeConversation(item, mode))
			.filter((item): item is StoredConversation => item !== null)
			.sort((a, b) => b.updatedAt - a.updatedAt)
			.slice(0, CHAT_HISTORY_LIMITS.maxConversations);
		const render = () =>
			JSON.stringify({
				version: CHAT_HISTORY_VERSION,
				mode,
				generation: gen,
				privacyRevision: privacy,
				choice,
				conversations: kept
			});
		let json = render();
		while (serializedBytes(json) > CHAT_HISTORY_LIMITS.maxStoredBytes && kept.length > 1) {
			kept = kept.slice(0, -1);
			json = render();
		}
		while (serializedBytes(json) > CHAT_HISTORY_LIMITS.maxStoredBytes && kept.length === 1) {
			const only = kept[0];
			if (!only || only.messages.length === 0) break;
			const trimmed = trimMessages(only.messages, Math.max(0, only.messages.length - 2));
			kept = trimmed.length === 0 ? [] : [{ ...only, messages: trimmed }];
			json = render();
		}
		storage.setItem(historyKey(mode), json);
		return null;
	} catch {
		return CHAT_HISTORY_STORAGE_ERROR;
	}
}

/**
 * Write an empty v2 envelope at the given generation (callers hold the
 * per-mode lock and pass current generation + 1 for a clear). The
 * generation advance — not a tombstone list — is what stops stale
 * writers resurrecting cleared records. Never throws.
 */
export function clearHistory(
	mode: ChatHistoryMode,
	storage: ChatHistoryStorage | null = defaultStorage(),
	generation = 0,
	privacyRevision = 0,
	choice: ChatHistoryChoice | null = null
): string | null {
	if (storage === null) return CHAT_HISTORY_STORAGE_ERROR;
	try {
		storage.setItem(
			historyKey(mode),
			JSON.stringify({
				version: CHAT_HISTORY_VERSION,
				mode,
				generation: sanitizeGeneration(generation) ?? 0,
				privacyRevision: sanitizeGeneration(privacyRevision) ?? 0,
				choice,
				conversations: []
			})
		);
		return null;
	} catch {
		return CHAT_HISTORY_STORAGE_ERROR;
	}
}

/**
 * The saved per-mode choice, or null when the user has not chosen yet.
 * The envelope's `choice` field is authoritative when present; legacy
 * per-mode/shared keys are read-only migration fallbacks. A corrupt
 * envelope falls back to the legacy keys for display purposes only —
 * locked writes still fail closed on the corrupt envelope read.
 */
export function loadHistoryChoice(
	mode: ChatHistoryMode,
	storage: ChatHistoryStorage | null = defaultStorage()
): ChatHistoryChoice | null {
	if (storage === null) return null;
	try {
		const raw = storage.getItem(historyKey(mode));
		if (raw !== null && raw.length <= CHAT_HISTORY_MAX_RAW_CHARS) {
			try {
				const parsed = JSON.parse(raw) as Record<string, unknown>;
				if (
					parsed !== null &&
					typeof parsed === 'object' &&
					!Array.isArray(parsed) &&
					parsed.mode === mode &&
					(parsed.version === 1 || parsed.version === 2)
				) {
					const envelopeChoice = validChoice(parsed.choice);
					if (envelopeChoice !== null) return envelopeChoice;
				}
			} catch {
				// Corrupt envelope: fall through to legacy keys below.
			}
		}
		return readLegacyChoice(mode, storage);
	} catch {
		return null;
	}
}

/**
 * Legacy choice-key writer (per-mode key). The controller no longer
 * uses this for transitions — the envelope is authoritative — but it
 * remains the migration/seeding surface for older stored choices.
 * Returns null on success or an error string.
 */
export function saveHistoryChoice(
	mode: ChatHistoryMode,
	choice: ChatHistoryChoice,
	storage: ChatHistoryStorage | null = defaultStorage()
): string | null {
	if (storage === null) return CHAT_HISTORY_STORAGE_ERROR;
	try {
		storage.setItem(chatHistoryChoiceStorageKey(mode), choice);
		return null;
	} catch {
		return CHAT_HISTORY_STORAGE_ERROR;
	}
}
