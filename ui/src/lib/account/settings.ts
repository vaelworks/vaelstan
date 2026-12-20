/**
 * Browser-local personal settings for the sample workspace.
 *
 * One storage key holds the whole local profile: an opaque stable local
 * id (generated once, never sent anywhere), the display name, an optional
 * portrait override, and the density / motion preferences. Nothing here
 * is an account, signs in, or leaves the browser; clearing site storage
 * resets to the defaults below.
 *
 * Reading never throws and writing reports failure as a message instead
 * of throwing, matching the workspace file storage: corrupt or unknown
 * values fall back to defaults field by field, and a failed save keeps
 * the in-memory setting applied for the current tab while surfacing an
 * error in the dialog that made the change.
 *
 * Applying settings only sets `data-vael-density` / `data-vael-motion`
 * attributes on the root element, so editor focus, selection, scroll,
 * caret, and drafts are untouched — changing a setting never remounts
 * the editor or chat. The whole-theme preference is owned separately
 * (`lib/theme.ts`); these settings never carry a skin or colour choice.
 * Legacy `skin` / `skinMotionAllowed` fields in stored v1 profiles are
 * consumed once by the v1-to-v2 theme migration and are not carried
 * into new saves.
 */
import { canonicalAvatarId } from './avatars.js';

/** Row spacing preference. Compact never shrinks coarse-pointer targets. */
export type DensityPreference = 'comfortable' | 'compact';

/**
 * Motion preference: follow the operating system (`system`), never
 * animate (`reduced`), or allow motion where the design offers it
 * (`allowed`). Motion still respects the system reduced-motion setting.
 */
export type MotionPreference = 'system' | 'reduced' | 'allowed';

/** The complete browser-local personal settings object (schema v1). */
export interface PersonalSettings {
	version: 1;
	/** Opaque stable local profile id; assigns the default portrait. */
	localId: string;
	/** Display name shown on the account trigger and in the menu. */
	displayName: string;
	/**
	 * Canonical approved portrait id chosen by the user, or null for the
	 * assigned one. Legacy stored ids are migrated to canonical ids on
	 * load (see `sanitizePersonalSettings`), never stored as-is.
	 */
	avatarOverride: string | null;
	density: DensityPreference;
	motion: MotionPreference;
}

/** Storage key for the personal settings object. */
export const PERSONAL_SETTINGS_STORAGE_KEY = 'vaelstan:sample-workspace:personal-settings:v1';

/** Fallback display name whenever the stored name is empty or invalid. */
export const DEFAULT_DISPLAY_NAME = 'Local user';

/** Maximum display-name length kept from user input. */
export const MAX_DISPLAY_NAME_LENGTH = 40;

/** Density options in picker order, with user-facing labels. */
export const DENSITY_OPTIONS: ReadonlyArray<{ value: DensityPreference; label: string }> = [
	{ value: 'comfortable', label: 'Comfortable' },
	{ value: 'compact', label: 'Compact' }
];

/** Motion options in picker order, with user-facing labels. */
export const MOTION_OPTIONS: ReadonlyArray<{ value: MotionPreference; label: string }> = [
	{ value: 'system', label: 'Use system setting' },
	{ value: 'reduced', label: 'Reduced' },
	{ value: 'allowed', label: 'Allow motion' }
];

/**
 * Sample defaults a new local profile starts from. The application
 * defaults preview shows these read-only: they describe this sample in
 * this browser only, grant no permissions, and change nothing for anyone
 * else.
 */
export const LOCAL_SAMPLE_DEFAULTS = {
	displayName: DEFAULT_DISPLAY_NAME,
	density: 'comfortable' as DensityPreference,
	motion: 'system' as MotionPreference
};

/** Message shown when personal settings cannot be read or saved. */
export const SETTINGS_STORAGE_ERROR =
	'Personal settings could not be saved in this browser. Changes apply for this tab only.';

/** Generate an opaque local profile id. Never throws. */
export function createLocalId(): string {
	try {
		const cryptoObject = globalThis.crypto as Crypto | undefined;
		if (typeof cryptoObject?.randomUUID === 'function') return cryptoObject.randomUUID();
		if (typeof cryptoObject?.getRandomValues === 'function') {
			const bytes = new Uint8Array(16);
			cryptoObject.getRandomValues(bytes);
			return `local-${Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('')}`;
		}
	} catch {
		// Fall through to the timestamp-based id below.
	}
	return `local-${Date.now().toString(36)}-${Math.floor(Math.random() * 0xffffffff).toString(36)}`;
}

/** Trim and bound a display name, falling back to the default when empty. */
export function sanitizeDisplayName(value: unknown): string {
	if (typeof value !== 'string') return DEFAULT_DISPLAY_NAME;
	const trimmed = value.trim().slice(0, MAX_DISPLAY_NAME_LENGTH).trim();
	return trimmed === '' ? DEFAULT_DISPLAY_NAME : trimmed;
}

/**
 * Coerce unknown stored data into valid personal settings, field by
 * field. Unknown densities and motions fall back; a stored portrait
 * override is migrated to its canonical id here, at the storage read
 * boundary, before validation (legacy ids map by slot via
 * `canonicalAvatarId`; truly unknown values clear to null). Every other
 * field is preserved as stored. A missing local id is replaced with
 * `fallbackLocalId` so the assigned portrait stays stable for the
 * stored object.
 */
export function sanitizePersonalSettings(
	value: unknown,
	fallbackLocalId: string = createLocalId()
): PersonalSettings {
	const record =
		value !== null && typeof value === 'object' && !Array.isArray(value)
			? (value as Record<string, unknown>)
			: {};
	const localId =
		typeof record.localId === 'string' && record.localId.trim() !== ''
			? record.localId
			: fallbackLocalId;
	return {
		version: 1,
		localId,
		displayName: sanitizeDisplayName(record.displayName),
		avatarOverride: canonicalAvatarId(record.avatarOverride),
		density:
			record.density === 'compact' || record.density === 'comfortable'
				? record.density
				: LOCAL_SAMPLE_DEFAULTS.density,
		motion:
			record.motion === 'system' || record.motion === 'reduced' || record.motion === 'allowed'
				? record.motion
				: LOCAL_SAMPLE_DEFAULTS.motion
	};
}

/** Default personal settings for a fresh local profile with `localId`. */
export function defaultPersonalSettings(localId: string = createLocalId()): PersonalSettings {
	return {
		version: 1,
		localId,
		displayName: DEFAULT_DISPLAY_NAME,
		avatarOverride: null,
		density: LOCAL_SAMPLE_DEFAULTS.density,
		motion: LOCAL_SAMPLE_DEFAULTS.motion
	};
}

export interface LoadPersonalSettingsResult {
	/** Settings to use (defaults when storage was absent or unreadable). */
	settings: PersonalSettings;
	/** Human-readable problem to show the user, or null when clean. */
	error: string | null;
}

/**
 * Persist settings. Returns null on success or an error message to
 * surface; the in-memory settings stay applied either way.
 */
export function persistPersonalSettings(settings: PersonalSettings): string | null {
	try {
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, JSON.stringify(settings));
		return null;
	} catch {
		return SETTINGS_STORAGE_ERROR;
	}
}

/**
 * Read personal settings. Never throws. A first run generates the opaque
 * local id and saves it straight away so the assigned portrait is stable
 * across reloads; if that save (or the read) fails, defaults are returned
 * with an error message and the id still applies for this tab. A stored
 * legacy portrait override is migrated to its canonical id in the
 * returned settings (see `sanitizePersonalSettings`) but is not written
 * back here: the canonical id reaches storage on the next successful
 * settings commit, and stays in memory for this tab if that save fails.
 */
export function loadPersonalSettings(): LoadPersonalSettingsResult {
	try {
		const raw = localStorage.getItem(PERSONAL_SETTINGS_STORAGE_KEY);
		if (raw === null) {
			const settings = defaultPersonalSettings();
			return { settings, error: persistPersonalSettings(settings) };
		}
		let parsed: unknown;
		try {
			parsed = JSON.parse(raw);
		} catch {
			// Corrupt stored value: restore defaults (saving the replacement
			// is best-effort) and tell the user the stored settings were lost.
			const settings = defaultPersonalSettings();
			persistPersonalSettings(settings);
			return { settings, error: SETTINGS_STORAGE_ERROR };
		}
		return { settings: sanitizePersonalSettings(parsed), error: null };
	} catch {
		return { settings: defaultPersonalSettings(), error: SETTINGS_STORAGE_ERROR };
	}
}

/**
 * Apply settings to a root element by setting the density / motion
 * data attributes the stylesheet keys on. Attribute-only: nothing
 * remounts. Theme attributes are owned by `lib/theme.ts` and are
 * never touched here.
 */
export function applyPersonalSettings(settings: PersonalSettings, root: HTMLElement): void {
	root.setAttribute('data-vael-density', settings.density);
	root.setAttribute('data-vael-motion', settings.motion);
}
