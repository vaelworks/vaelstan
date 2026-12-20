/**
 * Engine-agnostic editor contract.
 *
 * The parent page owns drafts, carets, saved contents, theme, and
 * search; an editor engine is a controlled mirror of one document.
 * Adapters translate between flat UTF-16 code-unit offsets (the
 * parent's contract everywhere, matching JavaScript string indices
 * and `search.ts`) and each engine's native position model, entirely
 * inside the adapter. Programmatic document changes (`setDocument`,
 * `resetDocument`) never fire `onContent`, so switching files,
 * engines, or themes cannot corrupt dirty state.
 *
 * Engines: CodeMirror 6 is the default and loads lazily. Monaco is
 * opt-in, explicit, lazy, and desktop-only (fine pointer + hover);
 * it is never loaded on touch. A plain textarea serves as the
 * fallback when an engine cannot load and for no-JS/jsdom contexts.
 * Undo history does not transfer across engines; switching engines
 * preserves document, caret, and focus only.
 *
 * Editor palettes (`theme.ts`) are independent of the application
 * themes: either engine can be restyled live through
 * `setPalette` without remounting, so drafts, caret, selection,
 * focus, and undo all survive a palette change.
 */
import type { EditorPalette } from './theme.js';

/** Which editor surface is active. */
export type EditorEngineId = 'codemirror' | 'monaco' | 'textarea';

/**
 * Handle the parent uses to drive whichever engine is mounted.
 * `jumpTo` clamps offsets to the document and scrolls the target
 * into view. `flush()` resolves once queued engine work (mount,
 * document switch, reset) has been applied.
 */
export interface EditorHandle {
	focus(): void;
	jumpTo(offset: number, end?: number): void;
	getCaret(): number;
	getSelection(): { start: number; end: number };
	setDocument(path: string, content: string): Promise<void>;
	resetDocument(path: string, content: string): Promise<void>;
	/**
	 * Apply an editor palette (or `null` to follow the application
	 * tokens) without remounting: document, caret, selection, focus,
	 * and undo history are all preserved.
	 */
	setPalette(palette: EditorPalette | null): void;
	flush(): Promise<void>;
	destroy(): void;
}

/** Callbacks every engine reports through. */
export interface EditorCallbacks {
	onContent: (content: string, caretOffset: number) => void;
	onCaret: (offset: number) => void;
	/**
	 * Current workspace drafts by canonical path (including unsaved
	 * edits), for cross-file JS/TS intelligence. Optional: engines
	 * without it fall back to intelligence over the active file
	 * alone. Never used for JSON/YAML schema features.
	 */
	getWorkspaceFiles?: () => Readonly<Record<string, string>>;
}

/** localStorage key for the persisted editor-engine preference. */
export const EDITOR_ENGINE_STORAGE_KEY = 'vaelstan:sample-workspace:editor-engine:v1';

function isEngineId(value: unknown): value is EditorEngineId {
	return value === 'codemirror' || value === 'monaco' || value === 'textarea';
}

/**
 * Read the persisted engine preference. Defaults to CodeMirror.
 * Monaco is only ever returned as the *stored* preference here;
 * `effectiveEngine` decides whether it may actually load.
 */
export function readEnginePreference(): EditorEngineId {
	try {
		const stored = localStorage.getItem(EDITOR_ENGINE_STORAGE_KEY);
		return isEngineId(stored) ? stored : 'codemirror';
	} catch {
		return 'codemirror';
	}
}

/** Persist the engine preference for the next load. Never throws. */
export function storeEnginePreference(engine: EditorEngineId): void {
	try {
		localStorage.setItem(EDITOR_ENGINE_STORAGE_KEY, engine);
	} catch {
		// Private mode or full storage: the live choice still applies.
	}
}

/**
 * True on desktop-class pointers (fine pointer with hover), where
 * Monaco may load. Capability-based, never user-agent sniffing.
 * False in jsdom and on touch-primary devices.
 */
export function isFinePointer(): boolean {
	if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
	try {
		return (
			window.matchMedia('(pointer: fine)').matches && window.matchMedia('(hover: hover)').matches
		);
	} catch {
		return false;
	}
}

/**
 * The engine that may actually mount for a preference. A stored
 * Monaco preference on a touch-primary device resolves to
 * CodeMirror — Monaco is never loaded there.
 */
export function effectiveEngine(preference: EditorEngineId): EditorEngineId {
	if (preference === 'monaco' && !isFinePointer()) return 'codemirror';
	return preference;
}

/** Clamp a UTF-16 offset to `[0, length]`. */
export function clampOffset(offset: number, length: number): number {
	return Math.max(0, Math.min(Math.floor(offset), length));
}
