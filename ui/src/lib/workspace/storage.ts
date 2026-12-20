/**
 * Browser-local persistence for saved file contents.
 *
 * Saves live under one localStorage key as a JSON object mapping
 * workspace path to saved content. Reading never throws: failures
 * (storage unavailable, corrupt JSON) come back as an error string so
 * the UI can surface them while falling back to bundled content.
 * Writing returns an error string instead of throwing for the same
 * reason; the draft stays editable either way.
 */
const STORAGE_KEY = 'vaelstan:sample-workspace:saved-files:v1';

export interface LoadResult {
	/** Saved content by path; absent paths use their bundled content. */
	saved: Record<string, string>;
	/** Human-readable problem to show the user, or null when clean. */
	error: string | null;
}

/** Read all browser-local saves. Never throws. */
export function loadSavedFiles(): LoadResult {
	try {
		const raw = localStorage.getItem(STORAGE_KEY);
		if (raw === null) return { saved: {}, error: null };
		const parsed: unknown = JSON.parse(raw);
		if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
			return {
				saved: {},
				error: 'Saved files in this browser could not be read; showing the bundled copies.'
			};
		}
		const saved: Record<string, string> = {};
		for (const [path, value] of Object.entries(parsed)) {
			if (typeof value === 'string') saved[path] = value;
		}
		return { saved, error: null };
	} catch {
		return {
			saved: {},
			error: 'Saved files in this browser could not be read; showing the bundled copies.'
		};
	}
}

/**
 * Persist one file's saved content. Returns null on success or an
 * error message to surface. The caller keeps the unsaved draft, so a
 * failed save loses nothing but the persistence itself.
 */
export function persistSavedFile(path: string, content: string): string | null {
	try {
		const { saved } = loadSavedFiles();
		saved[path] = content;
		localStorage.setItem(STORAGE_KEY, JSON.stringify(saved));
		return null;
	} catch {
		return `Could not save ${path} in this browser. Keep the tab open; your edits are still here.`;
	}
}
