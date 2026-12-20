/**
 * Browser-local persistence for the dashboard.
 *
 * Dedicated key (`vaelstan:dashboard:v1`), separate from workspace
 * drafts, chat history and personal settings. Nothing is written until
 * the user saves an edit session; a failed write (quota, unavailable
 * storage) leaves the previously saved dashboard untouched and is
 * reported, never swallowed. Stored JSON is re-validated on load with
 * the same schema as YAML imports.
 */
import { validateDashboardConfig } from './schema.js';
import { withinCanonicalByteCap } from './yaml.js';
import { DASHBOARD_LIMITS } from './types.js';
import type { DashboardConfig } from './types.js';

/** The one localStorage key this surface owns. */
export const DASHBOARD_STORAGE_KEY = 'vaelstan:dashboard:v1';

/** The storage surface persistence needs (real `localStorage` or a double). */
export interface DashboardStorage {
	getItem(key: string): string | null;
	setItem(key: string, value: string): void;
	removeItem(key: string): void;
}

function defaultStorage(): DashboardStorage | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

export interface LoadDashboardResult {
	/** Stored config, or null when nothing valid is stored. */
	config: DashboardConfig | null;
	/** Human-readable problem when storage held unreadable/invalid data. */
	error: string | null;
}

/** Load the saved dashboard, validating it like an import. */
export function loadDashboard(
	storage: DashboardStorage | null = defaultStorage()
): LoadDashboardResult {
	if (storage === null) return { config: null, error: null };
	let raw: string | null;
	try {
		raw = storage.getItem(DASHBOARD_STORAGE_KEY);
	} catch {
		return { config: null, error: 'Saved dashboard could not be read in this browser.' };
	}
	if (raw === null) return { config: null, error: null };
	try {
		const result = validateDashboardConfig(JSON.parse(raw) as unknown);
		// A stored config whose canonical YAML exceeds the import cap
		// could never be re-imported; treat it like invalid data (the
		// stored value itself is left untouched).
		if (result.ok && !withinCanonicalByteCap(result.config)) {
			return {
				config: null,
				error: `Saved dashboard exceeds the ${DASHBOARD_LIMITS.maxYamlBytes}-byte YAML limit. Showing the default layout.`
			};
		}
		if (result.ok) return { config: result.config, error: null };
		return {
			config: null,
			error: `Saved dashboard is invalid (${result.errors[0] ?? 'unknown error'}). Showing the default layout.`
		};
	} catch {
		return {
			config: null,
			error: 'Saved dashboard could not be read. Showing the default layout.'
		};
	}
}

export type SaveDashboardResult = { ok: true } | { ok: false; error: string };

/**
 * Persist a dashboard atomically: validate, then a single `setItem`.
 * On failure the previously saved value is left as-is and the caller
 * keeps its in-memory saved state.
 */
export function saveDashboard(
	config: DashboardConfig,
	storage: DashboardStorage | null = defaultStorage()
): SaveDashboardResult {
	const result = validateDashboardConfig(config);
	if (!result.ok) {
		return { ok: false, error: `Dashboard not saved: ${result.errors.join('; ')}` };
	}
	// Enforce the canonical byte cap before persisting: a schema-valid
	// config (many multibyte notes) can serialize beyond what import
	// would accept, and must never be saved in that state.
	if (!withinCanonicalByteCap(result.config)) {
		return {
			ok: false,
			error: `Dashboard not saved: its YAML exceeds ${DASHBOARD_LIMITS.maxYamlBytes} UTF-8 bytes, so it could not be re-imported. Remove or shorten some content.`
		};
	}
	if (storage === null) {
		return { ok: false, error: 'Dashboard not saved: browser storage is unavailable.' };
	}
	try {
		storage.setItem(DASHBOARD_STORAGE_KEY, JSON.stringify(result.config));
		return { ok: true };
	} catch {
		return {
			ok: false,
			error:
				'Dashboard not saved: browser storage is full or unavailable. Your previous saved layout is unchanged.'
		};
	}
}

/** Remove the saved dashboard (the next load falls back to the default). */
export function clearSavedDashboard(
	storage: DashboardStorage | null = defaultStorage()
): SaveDashboardResult {
	if (storage === null) {
		return { ok: false, error: 'Browser storage is unavailable.' };
	}
	try {
		storage.removeItem(DASHBOARD_STORAGE_KEY);
		return { ok: true };
	} catch {
		return { ok: false, error: 'Saved dashboard could not be removed in this browser.' };
	}
}
