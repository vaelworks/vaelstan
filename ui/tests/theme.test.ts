import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
	HIGH_CONTRAST_THEME_IDS,
	LEGACY_SKIN_MIGRATION,
	PERSONAL_SETTINGS_STORAGE_KEY,
	SYSTEM_THEME_IDS,
	THEME_GROUPS,
	THEME_LEGACY_STORAGE_KEY,
	THEME_OPTIONS,
	THEME_PICKER_SECTIONS,
	THEME_STORAGE_KEY,
	applyThemePreference,
	isThemePreference,
	readThemePreference,
	resolveWholeThemePreference,
	storeThemePreference,
	themeOption
} from '#lib/theme.js';
import { vi } from 'vitest';

describe('theme preferences', () => {
	afterEach(() => localStorage.clear());

	it('offers System plus the generated themes in picker order', () => {
		expect(THEME_OPTIONS.map((option) => option.value)).toEqual([
			'system',
			'shades-of-jade',
			'osaka-jade',
			'jade-citadel',
			'jade-scroll',
			'midnight-cobalt',
			'alabaster-cobalt',
			'basic-white',
			'basic-black',
			'omarchy-tokyo-night',
			'omarchy-starship',
			'omarchy-anduril-bluechip',
			'omarchy-hackerman',
			'omarchy-lumon',
			'omarchy-white',
			'obsidian-silver',
			'alabaster-silver',
			'obsidian-slate',
			'alabaster-creme',
			'catppuccin-mocha',
			'catppuccin-latte',
			'catppuccin-frappe',
			'catppuccin-macchiato',
			'omarchy-ethereal',
			'omarchy-flexoki-light',
			'omarchy-gruvbox',
			'omarchy-kanagawa',
			'omarchy-last-horizon',
			'omarchy-nord',
			'omarchy-ristretto',
			'omarchy-rose-pine',
			'omarchy-solitude',
			'omarchy-lupine',
			'omarchy-jade-horse',
			'omarchy-everforest',
			'omarchy-miasma',
			'omarchy-retro-82',
			'obsidian-amethyst',
			'alabaster-amethyst',
			'vercel',
			'vercel-light',
			'omarchy-matte-black',
			'omarchy-vantablack',
			'high-contrast-dark',
			'high-contrast-light',
			'winter-yuletide',
			'halloween',
			'st-patricks',
			'spring-easter',
			'storybook',
			'pixel-chronicle',
			'fantasy-christmas',
			'white-christmas'
		]);
	});

	it('groups named themes as VaelJS, Bright, Muted, Classic, Contrast, and Expressive', () => {
		expect(THEME_GROUPS.map((group) => group.label)).toEqual([
			'VaelJS',
			'Bright',
			'Muted',
			'Classic',
			'Contrast',
			'Expressive'
		]);
		expect(THEME_PICKER_SECTIONS.map((section) => [section.id, section.options.length])).toEqual([
			['system', 1],
			['vaeljs', 4],
			['bright', 10],
			['muted', 22],
			['classic', 6],
			['contrast', 2],
			['expressive', 8]
		]);
		for (const section of THEME_PICKER_SECTIONS.slice(1)) {
			for (const option of section.options) {
				expect(option.group).toBe(section.id);
			}
		}
		expect(SYSTEM_THEME_IDS).toEqual({
			preference: 'system',
			dark: 'obsidian-amethyst',
			light: 'alabaster-amethyst'
		});
	});

	it('carries named canvas, surface, and accent swatches for every preference', () => {
		for (const option of THEME_OPTIONS) {
			expect(option.swatches.map((swatch) => swatch.name)).toEqual(
				option.value === 'system'
					? ['Dark canvas', 'Light canvas', 'Accent']
					: ['Canvas', 'Surface', 'Accent']
			);
			for (const swatch of option.swatches) {
				expect(swatch.value).toMatch(/^#[0-9A-F]{6}$/);
			}
		}
		const jade = themeOption('shades-of-jade');
		expect(jade.swatches[0].value).toBe('#040C08');
		expect(jade.swatches[2].value).toBe('#6CE8A5');
	});

	it('system removes both attributes so the stylesheet fallback resolves', () => {
		const root = document.createElement('html');
		applyThemePreference('obsidian-amethyst', root);
		applyThemePreference('system', root);
		expect(root.hasAttribute('data-vael-theme')).toBe(false);
		expect(root.hasAttribute('data-theme')).toBe(false);
	});

	it('named themes set the data-vael-theme/data-theme pair the stylesheet expects', () => {
		const root = document.createElement('html');
		for (const option of THEME_OPTIONS) {
			if (option.mode === null) continue;
			applyThemePreference(option.value, root);
			expect(root.getAttribute('data-vael-theme')).toBe(option.value);
			expect(root.getAttribute('data-theme')).toBe(option.mode);
		}
	});

	it('falls back to System for unknown preference values', () => {
		expect(themeOption('bogus').value).toBe('system');
		expect(themeOption(null).value).toBe('system');
		expect(isThemePreference('midnight-cobalt')).toBe(true);
		expect(isThemePreference('bogus')).toBe(false);
	});

	it('persists the preference and defaults unknown values to system', () => {
		expect(THEME_STORAGE_KEY).toBe('vaelstan:sample-workspace:theme-preference:v2');
		expect(THEME_LEGACY_STORAGE_KEY).toBe('vaelstan:sample-workspace:theme-preference:v1');
		expect(PERSONAL_SETTINGS_STORAGE_KEY).toBe('vaelstan:sample-workspace:personal-settings:v1');
		expect(readThemePreference()).toBe('system');
		storeThemePreference('high-contrast-light');
		expect(readThemePreference()).toBe('high-contrast-light');
		localStorage.setItem(THEME_STORAGE_KEY, 'bogus');
		expect(readThemePreference()).toBe('system');
	});

	it('ships the generated prepaint script with no hand-copied mode map in the template', () => {
		const shipped = readFileSync(join(process.cwd(), 'static/theme-prepaint.js'), 'utf8');
		const canonical = readFileSync(
			join(process.cwd(), '../vaelstan-themes/src/builtins/prepaint-extended.js'),
			'utf8'
		);
		expect(shipped).toBe(canonical);
		for (const option of THEME_OPTIONS) {
			if (option.mode === null) continue;
			expect(shipped).toContain(`"${option.value}": "${option.mode}"`);
		}
		const template = readFileSync(join(process.cwd(), 'src/app.html'), 'utf8');
		expect(template).toContain('<script src="/theme-prepaint.js"></script>');
		for (const option of THEME_OPTIONS) {
			expect(template).not.toContain(option.value);
		}
		expect(shipped).toContain(THEME_STORAGE_KEY);
		expect(shipped).toContain(THEME_LEGACY_STORAGE_KEY);
		expect(shipped).toContain(PERSONAL_SETTINGS_STORAGE_KEY);
	});
});

describe('whole-theme v1 migration', () => {
	afterEach(() => {
		localStorage.clear();
		vi.restoreAllMocks();
	});

	it('resolves precedence: v2 wins, then high contrast, then skin, then legacy colour', () => {
		expect(HIGH_CONTRAST_THEME_IDS).toEqual(['high-contrast-dark', 'high-contrast-light']);
		// A present v2 choice always wins, including system and invalid values.
		expect(resolveWholeThemePreference('jade-scroll', 'obsidian-amethyst', 'halloween')).toBe(
			'jade-scroll'
		);
		expect(resolveWholeThemePreference('system', 'obsidian-amethyst', 'winter-yuletide')).toBe(
			'system'
		);
		expect(resolveWholeThemePreference('bogus', 'halloween', 'halloween')).toBe('system');
		// High contrast is retained over a legacy skin.
		expect(resolveWholeThemePreference(null, 'high-contrast-dark', 'halloween')).toBe(
			'high-contrast-dark'
		);
		expect(resolveWholeThemePreference(null, 'high-contrast-light', 'winter-yuletide')).toBe(
			'high-contrast-light'
		);
		// Every legacy skin migrates to its whole theme over a stored colour.
		for (const [skin, themeId] of Object.entries(LEGACY_SKIN_MIGRATION)) {
			expect(resolveWholeThemePreference(null, 'obsidian-amethyst', skin), skin).toBe(themeId);
			expect(resolveWholeThemePreference(null, null, skin), `${skin} alone`).toBe(themeId);
			expect(resolveWholeThemePreference(null, 'system', skin), `${skin} over system`).toBe(
				themeId
			);
		}
		// Professional, missing, or unknown skins preserve the legacy colour.
		expect(resolveWholeThemePreference(null, 'alabaster-cobalt', 'professional')).toBe(
			'alabaster-cobalt'
		);
		expect(resolveWholeThemePreference(null, 'alabaster-cobalt', null)).toBe('alabaster-cobalt');
		expect(resolveWholeThemePreference(null, 'alabaster-cobalt', 'bogus-skin')).toBe(
			'alabaster-cobalt'
		);
		expect(resolveWholeThemePreference(null, 'system', 'professional')).toBe('system');
		expect(resolveWholeThemePreference(null, null, null)).toBe('system');
		expect(resolveWholeThemePreference(null, 'bogus', 'bogus-skin')).toBe('system');
		expect(Object.keys(LEGACY_SKIN_MIGRATION).sort()).toEqual([
			'halloween',
			'pixel-chronicle',
			'spring-easter',
			'st-patricks',
			'storybook',
			'winter-yuletide'
		]);
		expect(LEGACY_SKIN_MIGRATION['professional']).toBeUndefined();
	});

	/** Execute the shipped generated prepaint script against fake storage. */
	function runPrepaint(
		store: Record<string, string>,
		options: { denyGet?: boolean; denySet?: boolean } = {}
	): { attrs: Record<string, string>; store: Record<string, string> } {
		const shipped = readFileSync(join(process.cwd(), 'static/theme-prepaint.js'), 'utf8');
		const attrs: Record<string, string> = {};
		const fakeStorage = {
			getItem(key: string): string | null {
				if (options.denyGet) throw new Error('denied');
				return key in store ? store[key] : null;
			},
			setItem(key: string, value: string): void {
				if (options.denySet) throw new Error('denied');
				store[key] = value;
			}
		};
		const fakeDocument = {
			documentElement: {
				setAttribute(name: string, value: string): void {
					attrs[name] = value;
				}
			}
		};
		new Function('localStorage', 'document', shipped)(fakeStorage, fakeDocument);
		return { attrs, store };
	}

	const settingsWithSkin = (skin: string): string =>
		JSON.stringify({
			version: 1,
			localId: 'local-test-id',
			displayName: 'Ada',
			avatarOverride: null,
			density: 'compact',
			motion: 'reduced',
			skin,
			skinMotionAllowed: true
		});

	it('executes the generated prepaint: skin migrates, writes v2, leaves settings untouched', () => {
		const store: Record<string, string> = {
			[THEME_LEGACY_STORAGE_KEY]: 'obsidian-amethyst',
			[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin('winter-yuletide')
		};
		const { attrs } = runPrepaint(store);
		expect(attrs).toEqual({
			'data-vael-theme': 'winter-yuletide',
			'data-theme': 'dark'
		});
		expect(store[THEME_STORAGE_KEY]).toBe('winter-yuletide');
		const settings = JSON.parse(store[PERSONAL_SETTINGS_STORAGE_KEY]) as Record<string, unknown>;
		expect(settings.displayName).toBe('Ada');
		expect(settings.density).toBe('compact');
		expect(settings.motion).toBe('reduced');
		expect(settings.localId).toBe('local-test-id');
	});

	it('executes the generated prepaint: HC precedence, v2 wins, corrupt and denied storage', () => {
		let result = runPrepaint({
			[THEME_LEGACY_STORAGE_KEY]: 'high-contrast-light',
			[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin('halloween')
		});
		expect(result.attrs).toEqual({
			'data-vael-theme': 'high-contrast-light',
			'data-theme': 'light'
		});
		expect(result.store[THEME_STORAGE_KEY]).toBe('high-contrast-light');

		result = runPrepaint({
			[THEME_STORAGE_KEY]: 'system',
			[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin('halloween')
		});
		expect(result.attrs).toEqual({});

		result = runPrepaint({
			[THEME_LEGACY_STORAGE_KEY]: 'bogus',
			[PERSONAL_SETTINGS_STORAGE_KEY]: '{corrupt json'
		});
		expect(result.attrs).toEqual({});
		expect(result.store[THEME_STORAGE_KEY]).toBe('system');

		// Denied write: migrated theme still paints this load.
		result = runPrepaint(
			{
				[THEME_LEGACY_STORAGE_KEY]: 'obsidian-amethyst',
				[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin('storybook')
			},
			{ denySet: true }
		);
		expect(result.attrs['data-vael-theme']).toBe('storybook');

		// Denied read: no throw, system paint.
		result = runPrepaint({ [THEME_STORAGE_KEY]: 'halloween' }, { denyGet: true });
		expect(result.attrs).toEqual({});
	});

	it('hydration resolves exactly what the prepaint painted and never reapplies a stale skin', () => {
		localStorage.setItem(THEME_LEGACY_STORAGE_KEY, 'obsidian-amethyst');
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, settingsWithSkin('spring-easter'));
		const { attrs, store } = runPrepaint({
			[THEME_LEGACY_STORAGE_KEY]: 'obsidian-amethyst',
			[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin('spring-easter')
		});
		expect(attrs['data-vael-theme']).toBe('spring-easter');
		expect(store[THEME_STORAGE_KEY]).toBe('spring-easter');
		// Hydration in the real jsdom storage agrees with the prepaint.
		expect(readThemePreference()).toBe('spring-easter');
		expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('spring-easter');
		// A later explicit system choice blocks any stale skin forever.
		storeThemePreference('system');
		expect(readThemePreference()).toBe('system');
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, settingsWithSkin('halloween'));
		expect(readThemePreference()).toBe('system');
	});

	it('rejects inherited Object.prototype names in prepaint and hydration alike', () => {
		for (const bogus of ['toString', 'constructor', '__proto__', 'hasOwnProperty']) {
			const { attrs } = runPrepaint({ [THEME_STORAGE_KEY]: bogus });
			expect(attrs, bogus).toEqual({});
			localStorage.setItem(THEME_STORAGE_KEY, bogus);
			expect(readThemePreference(), bogus).toBe('system');
			localStorage.clear();
			// Legacy colour with an inherited-property name falls back too.
			const legacy = runPrepaint({ [THEME_LEGACY_STORAGE_KEY]: bogus });
			expect(legacy.attrs, `legacy ${bogus}`).toEqual({});
			expect(legacy.store[THEME_STORAGE_KEY], `legacy ${bogus}`).toBe('system');
			// A legacy skin named like an inherited property never migrates.
			const skinned = runPrepaint({
				[THEME_LEGACY_STORAGE_KEY]: 'obsidian-amethyst',
				[PERSONAL_SETTINGS_STORAGE_KEY]: settingsWithSkin(bogus)
			});
			expect(skinned.attrs['data-vael-theme'], `skin ${bogus}`).toBe('obsidian-amethyst');
		}
	});

	it('reports storage denial from storeThemePreference', () => {
		expect(storeThemePreference('halloween')).toBe(true);
		expect(readThemePreference()).toBe('halloween');
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		expect(storeThemePreference('storybook')).toBe(false);
	});

	it('hydration tolerates denied writes while resolving the migrated theme', () => {
		localStorage.setItem(THEME_LEGACY_STORAGE_KEY, 'obsidian-amethyst');
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, settingsWithSkin('pixel-chronicle'));
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		expect(readThemePreference()).toBe('pixel-chronicle');
	});
});
