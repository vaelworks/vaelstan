/**
 * App-wide browser-local settings, distinct from personal settings.
 *
 * These preferences belong to the app in this browser, not to a profile:
 * they persist under their own storage key, survive profile, theme, and
 * route changes, and can be changed from the Global settings cog without
 * opening the account menu. Personal settings (theme, editor palette,
 * density, motion, portrait) stay in the account menu; the application
 * defaults preview stays read-only. Nothing here is an admin or shared
 * server setting — there is no sign-in and nothing leaves this browser.
 */

/** Storage key for the app-wide settings JSON (separate from personal). */
export const APP_SETTINGS_STORAGE_KEY = 'vaelstan:sample-workspace:app-settings:v1';

/** App-wide browser-local preferences. */
export interface AppSettings {
	/** Show decorative artwork (theme scenes, holiday trim, header
	    illustrations, seasonal motion) across the app. Default on. */
	decorativeArtwork: boolean;
	/** Show the status bar. When off it stays available to screen
	    readers (visually hidden, still in the accessibility tree). */
	showStatusBar: boolean;
}

/** Defaults for a fresh browser profile. */
export const DEFAULT_APP_SETTINGS: AppSettings = {
	decorativeArtwork: true,
	showStatusBar: true
};

/** Stored settings plus any read error (never throws). */
export interface LoadAppSettingsResult {
	settings: AppSettings;
	error: string | null;
}

/** Coerce one persisted field to a boolean with a fallback. */
function boolField(value: unknown, fallback: boolean): boolean {
	return typeof value === 'boolean' ? value : fallback;
}

/** Read app-wide settings from browser storage. Never throws. */
export function loadAppSettings(): LoadAppSettingsResult {
	try {
		const raw = localStorage.getItem(APP_SETTINGS_STORAGE_KEY);
		if (raw === null) return { settings: { ...DEFAULT_APP_SETTINGS }, error: null };
		const parsed: unknown = JSON.parse(raw);
		if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
			return {
				settings: { ...DEFAULT_APP_SETTINGS },
				error: 'App settings in this browser could not be read; using defaults.'
			};
		}
		const record = parsed as Record<string, unknown>;
		return {
			settings: {
				decorativeArtwork: boolField(
					record.decorativeArtwork,
					DEFAULT_APP_SETTINGS.decorativeArtwork
				),
				showStatusBar: boolField(record.showStatusBar, DEFAULT_APP_SETTINGS.showStatusBar)
			},
			error: null
		};
	} catch {
		return {
			settings: { ...DEFAULT_APP_SETTINGS },
			error: 'App settings in this browser could not be read; using defaults.'
		};
	}
}

/** Persist app-wide settings. Returns null on success, else an error. */
export function persistAppSettings(settings: AppSettings): string | null {
	try {
		localStorage.setItem(APP_SETTINGS_STORAGE_KEY, JSON.stringify(settings));
		return null;
	} catch {
		return 'App settings could not be saved in this browser; this tab keeps them.';
	}
}

/**
 * App-wide settings state, created once in the shell. Setters update the
 * reactive state immediately (stronger gates still apply on top) and
 * persist best-effort; a failed save keeps the in-tab value and surfaces
 * the storage error, like the other local controllers.
 */
export class AppSettingsController {
	settings = $state<AppSettings>(
		typeof localStorage === 'undefined' ? { ...DEFAULT_APP_SETTINGS } : loadAppSettings().settings
	);
	storageError = $state<string | null>(
		typeof localStorage === 'undefined' ? null : loadAppSettings().error
	);

	/** Merge browser-local saves for the first client render too. */
	load(): void {
		if (typeof localStorage === 'undefined') return;
		const loaded = loadAppSettings();
		this.storageError = loaded.error;
		this.settings = loaded.settings;
	}

	/** Set the decorative-artwork gate (all themes, all decorative motion). */
	setDecorativeArtwork(value: boolean): void {
		this.#commit({ ...this.settings, decorativeArtwork: value });
	}

	/** Set status-bar visibility (screen-reader access is preserved). */
	setShowStatusBar(value: boolean): void {
		this.#commit({ ...this.settings, showStatusBar: value });
	}

	#commit(settings: AppSettings): void {
		this.settings = settings;
		this.storageError = persistAppSettings(settings);
	}
}
