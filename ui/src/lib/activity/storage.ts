/**
 * Browser-local persistence for the local activity log.
 *
 * One versioned localStorage key, mirroring `workspace/storage.ts` and
 * `account/settings.ts`: loading never throws, corrupt or unknown
 * entries are dropped field by field (persisted JSON is a trust
 * boundary on reload — an entry with an unknown kind/outcome, or any
 * free-text field, must not survive), and writing returns an error
 * string instead of throwing. Entries are capped at
 * {@link MAX_ACTIVITY_ENTRIES}, mirroring the server-mode log ring the
 * UI already uses.
 */
import {
	ACTIVITY_KINDS,
	type ActivityEntry,
	type ActivityKind,
	type ActivityOutcome
} from './client.js';

/** Storage key for the local activity log. */
export const ACTIVITY_STORAGE_KEY = 'vaelstan:sample-workspace:local-activity:v1';

/** Maximum retained entries (oldest dropped first). */
export const MAX_ACTIVITY_ENTRIES = 512;

/** Human-readable problem when the log cannot be read or saved. */
export const ACTIVITY_STORAGE_ERROR = 'Local activity could not be saved in this browser.';

/** Stable code shown in diagnostics for a storage problem. */
export const ACTIVITY_STORAGE_ERROR_CODE = 'storage_error';

const KIND_SET = new Set<string>(ACTIVITY_KINDS);
const OUTCOME_SET = new Set<string>([
	'ok',
	'error',
	'cancelled',
	'storage_error',
	'codemirror',
	'monaco',
	'textarea',
	'workspace',
	'chat',
	'logs',
	'diagnostics',
	'appearance',
	'components',
	'display_name',
	'avatar',
	'density',
	'motion',
	'skin',
	'skin_motion'
]);

export interface LoadActivityResult {
	/** Validated entries in sequence order (newest last). */
	entries: ActivityEntry[];
	/** Next local sequence number to assign. */
	nextSeq: number;
	/** Problem to surface, or null when clean. */
	error: string | null;
}

function sanitizeEntry(value: unknown): ActivityEntry | null {
	if (value === null || typeof value !== 'object' || Array.isArray(value)) return null;
	const record = value as Record<string, unknown>;
	if (typeof record.seq !== 'number' || !Number.isInteger(record.seq) || record.seq < 1) {
		return null;
	}
	if (typeof record.tsMs !== 'number' || !Number.isFinite(record.tsMs) || record.tsMs < 0) {
		return null;
	}
	if (typeof record.kind !== 'string' || !KIND_SET.has(record.kind)) return null;
	const entry: ActivityEntry = {
		seq: record.seq,
		tsMs: record.tsMs,
		kind: record.kind as ActivityKind
	};
	if (record.outcome !== undefined) {
		if (typeof record.outcome !== 'string' || !OUTCOME_SET.has(record.outcome)) return null;
		entry.outcome = record.outcome as ActivityOutcome;
	}
	return entry;
}

/** Read all browser-local activity. Never throws. */
export function loadActivity(): LoadActivityResult {
	try {
		const raw = localStorage.getItem(ACTIVITY_STORAGE_KEY);
		if (raw === null) return { entries: [], nextSeq: 1, error: null };
		let parsed: unknown;
		try {
			parsed = JSON.parse(raw);
		} catch {
			return { entries: [], nextSeq: 1, error: ACTIVITY_STORAGE_ERROR };
		}
		if (!Array.isArray(parsed)) return { entries: [], nextSeq: 1, error: ACTIVITY_STORAGE_ERROR };
		const entries: ActivityEntry[] = [];
		for (const item of parsed) {
			const entry = sanitizeEntry(item);
			if (entry !== null) entries.push(entry);
		}
		entries.sort((a, b) => a.seq - b.seq);
		const capped = entries.slice(-MAX_ACTIVITY_ENTRIES);
		const nextSeq = capped.reduce((max, entry) => Math.max(max, entry.seq), 0) + 1;
		return { entries: capped, nextSeq, error: null };
	} catch {
		return { entries: [], nextSeq: 1, error: ACTIVITY_STORAGE_ERROR };
	}
}

/**
 * Persist all entries (capped). Returns null on success or an error
 * message to surface. The in-memory entries stay either way.
 */
export function persistActivity(entries: readonly ActivityEntry[]): string | null {
	try {
		localStorage.setItem(
			ACTIVITY_STORAGE_KEY,
			JSON.stringify(entries.slice(-MAX_ACTIVITY_ENTRIES))
		);
		return null;
	} catch {
		return ACTIVITY_STORAGE_ERROR;
	}
}

/** Remove the stored activity log entirely. Never throws. */
export function clearActivityStorage(): string | null {
	try {
		localStorage.removeItem(ACTIVITY_STORAGE_KEY);
		return null;
	} catch {
		return ACTIVITY_STORAGE_ERROR;
	}
}
