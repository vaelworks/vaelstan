/**
 * Browser-local activity vocabulary for the static preview build.
 *
 * In static mode (see `capability.ts`) there is no server to tail, so
 * the Logs view shows this local activity instead: bounded entries
 * recorded from real actions in this browser (saves, theme and editor
 * changes, settings, navigation). The vocabulary is closed by
 * construction — `kind` and `outcome` are string-literal unions with
 * fixed labels — so prompt text, file paths or names, search queries,
 * display names, log lines, and storage error strings can never enter
 * an entry, however the recording code is called. Never widen these
 * unions with free text; add a new literal (and its label) instead.
 */

/** Closed set of recordable local actions. */
export type ActivityKind =
	| 'workspace.file_opened'
	| 'workspace.saved'
	| 'workspace.save_failed'
	| 'workspace.reset'
	| 'workspace.search_jump'
	| 'storage.read_failed'
	| 'appearance.theme_changed'
	| 'appearance.editor_palette_changed'
	| 'editor.engine_changed'
	| 'settings.changed'
	| 'chat.turn_finished'
	| 'view.opened';

/** Closed set of outcomes: stable codes and enum values only. */
export type ActivityOutcome =
	| 'ok'
	| 'error'
	| 'cancelled'
	| 'storage_error'
	| 'codemirror'
	| 'monaco'
	| 'textarea'
	| 'workspace'
	| 'chat'
	| 'logs'
	| 'diagnostics'
	| 'appearance'
	| 'components'
	| 'layouts'
	| 'admin'
	| 'display_name'
	| 'avatar'
	| 'density'
	| 'motion'
	| 'skin'
	| 'skin_motion';

/** Viewer severity derived from kind/outcome, never stored free-form. */
export type ActivityLevel = 'error' | 'warn' | 'info' | 'debug';

/** One bounded browser-local activity entry. */
export interface ActivityEntry {
	/** Local monotonically increasing sequence (per browser profile). */
	seq: number;
	/** Milliseconds since epoch when the action happened. */
	tsMs: number;
	kind: ActivityKind;
	outcome?: ActivityOutcome;
}

/** Every kind, in display order for derived summaries. */
export const ACTIVITY_KINDS: readonly ActivityKind[] = [
	'workspace.file_opened',
	'workspace.saved',
	'workspace.save_failed',
	'workspace.reset',
	'workspace.search_jump',
	'storage.read_failed',
	'appearance.theme_changed',
	'appearance.editor_palette_changed',
	'editor.engine_changed',
	'settings.changed',
	'chat.turn_finished',
	'view.opened'
];

const KIND_LABELS: Record<ActivityKind, string> = {
	'workspace.file_opened': 'File opened',
	'workspace.saved': 'File saved',
	'workspace.save_failed': 'File save failed',
	'workspace.reset': 'File reset',
	'workspace.search_jump': 'Search jump',
	'storage.read_failed': 'Local storage read failed',
	'appearance.theme_changed': 'Theme changed',
	'appearance.editor_palette_changed': 'Editor palette changed',
	'editor.engine_changed': 'Editor engine changed',
	'settings.changed': 'Setting changed',
	'chat.turn_finished': 'Chat turn finished',
	'view.opened': 'View opened'
};

const OUTCOME_LABELS: Record<ActivityOutcome, string> = {
	ok: 'OK',
	error: 'Error',
	cancelled: 'Cancelled',
	storage_error: 'Storage error',
	codemirror: 'CodeMirror',
	monaco: 'Monaco',
	textarea: 'Plain text',
	workspace: 'Workspace',
	chat: 'Chat',
	logs: 'Logs',
	diagnostics: 'Diagnostics',
	appearance: 'Appearance',
	components: 'Components',
	layouts: 'Layouts',
	admin: 'Admin Panel',
	display_name: 'Display name',
	avatar: 'Portrait',
	density: 'Density',
	motion: 'Motion',
	skin: 'Skin',
	skin_motion: 'Skin motion'
};

/** Plain-language label for a kind (also the filter/copy text). */
export function activityKindLabel(kind: ActivityKind): string {
	return KIND_LABELS[kind];
}

/** Plain-language label for an outcome. */
export function activityOutcomeLabel(outcome: ActivityOutcome): string {
	return OUTCOME_LABELS[outcome];
}

/**
 * Severity for an entry. Discrete user actions are `info`, navigation
 * and file/search jumps are `debug`, and failures are `error` (a failed
 * save or chat turn) or `warn` (storage read trouble, a stopped chat).
 */
export function activityLevel(entry: Pick<ActivityEntry, 'kind' | 'outcome'>): ActivityLevel {
	if (entry.kind === 'workspace.save_failed') return 'error';
	if (entry.kind === 'storage.read_failed') return 'warn';
	if (entry.kind === 'chat.turn_finished') {
		if (entry.outcome === 'error') return 'error';
		if (entry.outcome === 'cancelled') return 'warn';
		return 'info';
	}
	if (
		entry.kind === 'view.opened' ||
		entry.kind === 'workspace.file_opened' ||
		entry.kind === 'workspace.search_jump'
	) {
		return 'debug';
	}
	return 'info';
}

/** Severity ranks for the static-mode level filter. */
export const ACTIVITY_LEVEL_RANK: Record<ActivityLevel, number> = {
	error: 1,
	warn: 2,
	info: 3,
	debug: 4
};

/** Viewer-side minimum level for local activity (display only). */
export type ActivityViewerLevel = 'all' | ActivityLevel;
