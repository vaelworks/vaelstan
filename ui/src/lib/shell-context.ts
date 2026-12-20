import type { PersonalSettingsController } from '#lib/account/controller.svelte.js';
import type { AppSettingsController } from './app-settings.svelte.js';
import type { ActivityController } from '#lib/activity/controller.svelte.js';
import type { BackendMode } from '#lib/capability.js';
import type { ChatController } from '#lib/chat/controller.svelte.js';
import type { DiagnosticsController } from '#lib/diagnostics/controller.svelte.js';
import type { EditorPalette, EditorPaletteOverrideReason } from '#lib/editor/theme.js';
import type { LogsController } from '#lib/logs/controller.svelte.js';
import type { MetricsController } from '#lib/metrics/controller.svelte.js';
import type { WorkspaceController } from '#lib/workspace/controller.svelte.js';
import type { PersonalBackgroundController } from '#lib/background/controller.svelte.js';
import type { PersonalBackgroundSuppressedReason } from '#lib/background/personal-background.js';

/** Tabs of the global diagnostics dock (overlay over any route). */
export type DiagnosticsDockTab = 'logs' | 'traces' | 'metrics' | 'errors';

/**
 * Everything the persistent app shell (`(app)/+layout.svelte`) owns and
 * route pages consume via context: controllers created once so drafts,
 * caret, chat conversation, log entries, and metrics payloads survive
 * client-side navigation, plus the theme/editor-palette state and the
 * navigation callback. Getters on the shell's implementation keep the
 * theme values reactive for pages that read them.
 */
export interface AppShellContext {
	workspace: WorkspaceController;
	account: PersonalSettingsController;
	activity: ActivityController;
	chat: ChatController;
	logs: LogsController;
	metrics: MetricsController;
	diagnostics: DiagnosticsController;
	/** Build-time backend mode for this artifact. */
	mode: BackendMode;
	/** Current app theme preference (`system` or a theme id). */
	readonly themeValue: string;
	/** Current editor palette preference (`follow` or a palette id). */
	readonly editorPaletteValue: string;
	/** Palette the editor actually renders, or null when following. */
	readonly editorPaletteEffective: EditorPalette | null;
	/** Why a chosen palette is overridden, or null when none is. */
	readonly editorPaletteForcedReason: EditorPaletteOverrideReason | null;
	/** Expressive theme whose art may show, or null (ordinary/system/HC/suppressed). */
	readonly expressiveThemeId: string | null;
	/** Whether theme art files may be fetched under the data-saving gates. */
	readonly themeArtEnabled: boolean;
	/**
	 * Personal background state, owned by the shell. Theme-independent:
	 * it works under ordinary themes too and is never gated on
	 * `themeArtEnabled`.
	 */
	personalBackground: PersonalBackgroundController;
	/** Whether the personal backdrop may show right now. */
	readonly personalBackgroundVisible: boolean;
	/** Why the personal backdrop is suppressed, or null when it may show. */
	readonly personalBackgroundSuppressedReason: PersonalBackgroundSuppressedReason | null;
	/** Choose an app theme (attribute-only; records local activity). */
	onThemeChange: (value: string) => void;
	/** Choose an editor palette (records local activity). */
	onEditorPaletteChange: (value: string) => void;
	/** Open the app-wide Global settings sheet (artwork / status bar). */
	openGlobalSettings: () => void;
	/**
	 * Open the global diagnostics dock over the current route (no
	 * navigation; drafts and the underlying page stay untouched).
	 * Defaults to the dock's last-used tab.
	 */
	openDiagnosticsDock: (tab?: DiagnosticsDockTab) => void;
	/** App-wide browser-local settings (separate from personal settings). */
	appSettings: AppSettingsController;
	/** Navigate back to the workspace (client-side, no reload). */
	goHome: () => void | Promise<void>;
}

/** Context key for {@link AppShellContext}. */
export const APP_SHELL_CONTEXT = Symbol('vaelstan-shell');
