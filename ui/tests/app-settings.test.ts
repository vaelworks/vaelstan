import { afterEach, describe, expect, it } from 'vitest';
import {
	AppSettingsController,
	DEFAULT_APP_SETTINGS,
	loadAppSettings,
	persistAppSettings
} from '#lib/app-settings.svelte.js';

const KEY = 'vaelstan:sample-workspace:app-settings:v1';
const PERSONAL_KEY = 'vaelstan:sample-workspace:personal-settings:v1';

describe('app-wide settings', () => {
	afterEach(() => localStorage.clear());

	it('defaults both toggles on and persists under its own separate key', () => {
		const controller = new AppSettingsController();
		expect(controller.settings).toEqual(DEFAULT_APP_SETTINGS);
		controller.setDecorativeArtwork(false);
		controller.setShowStatusBar(false);
		expect(JSON.parse(localStorage.getItem(KEY) ?? '{}')).toEqual({
			decorativeArtwork: false,
			showStatusBar: false
		});
		// Separate from personal settings: untouched writes never land there.
		expect(localStorage.getItem(PERSONAL_KEY)).toBeNull();
		const reloaded = new AppSettingsController();
		expect(reloaded.settings).toEqual({ decorativeArtwork: false, showStatusBar: false });
	});

	it('survives reload through load/persist helpers and tolerates corrupt data', () => {
		expect(persistAppSettings({ decorativeArtwork: false, showStatusBar: true })).toBeNull();
		expect(loadAppSettings().settings).toEqual({
			decorativeArtwork: false,
			showStatusBar: true
		});
		localStorage.setItem(KEY, '{not json');
		const loaded = loadAppSettings();
		expect(loaded.settings).toEqual(DEFAULT_APP_SETTINGS);
		expect(loaded.error).toBeTruthy();
		localStorage.setItem(KEY, JSON.stringify({ decorativeArtwork: 'yes' }));
		expect(loadAppSettings().settings.decorativeArtwork).toBe(true);
	});
});
