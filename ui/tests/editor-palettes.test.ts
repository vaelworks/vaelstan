import { afterEach, describe, expect, it } from 'vitest';
import {
	EDITOR_PALETTES,
	EDITOR_PALETTE_FOLLOW,
	EDITOR_PALETTE_OPTIONS,
	EDITOR_PALETTE_SECTIONS,
	EDITOR_PALETTE_STORAGE_KEY,
	EDITOR_PALETTE_TOKEN_NAMES,
	FOLLOW_EDITOR_PALETTES_BY_THEME,
	FOLLOW_EDITOR_SAMPLE_TOKENS,
	editorPaletteById,
	editorPaletteCssVariables,
	editorPaletteCssVar,
	editorPaletteMonacoTheme,
	editorPaletteOption,
	editorSampleTokens,
	followEditorPaletteForTheme,
	isEditorPalettePreference,
	isHighContrastAppTheme,
	readEditorPalettePreference,
	resolveEffectiveEditorPalette,
	resolveEffectiveEditorPaletteForTheme,
	storeEditorPalettePreference,
	type EditorPaletteTokens
} from '#lib/editor/theme.js';

/** Parse a #RRGGBB colour into 0..1 RGB. */
function rgbOf(hex: string): [number, number, number] {
	return [
		Number.parseInt(hex.slice(1, 3), 16) / 255,
		Number.parseInt(hex.slice(3, 5), 16) / 255,
		Number.parseInt(hex.slice(5, 7), 16) / 255
	];
}

/** WCAG relative luminance of a #RRGGBB colour. */
function luminance(hex: string): number {
	const linear = rgbOf(hex).map((value) =>
		value <= 0.03928 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4)
	);
	return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
}

/** WCAG contrast ratio between two #RRGGBB colours. */
function contrast(a: string, b: string): number {
	const high = Math.max(luminance(a), luminance(b));
	const low = Math.min(luminance(a), luminance(b));
	return (high + 0.05) / (low + 0.05);
}

/** HSL hue/saturation of a #RRGGBB colour, for the zero-cyan guard. */
function hslOf(hex: string): { hue: number; saturation: number } {
	const [r, g, b] = rgbOf(hex);
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	const delta = max - min;
	const lightness = (max + min) / 2;
	const saturation = delta === 0 ? 0 : delta / (1 - Math.abs(2 * lightness - 1));
	let hue = 0;
	if (delta !== 0) {
		if (max === r) hue = 60 * (((g - b) / delta) % 6);
		else if (max === g) hue = 60 * ((b - r) / delta + 2);
		else hue = 60 * ((r - g) / delta + 4);
	}
	return { hue: (hue + 360) % 360, saturation };
}

/** OKLCH hue/chroma of a #RRGGBB colour, for the perceptual zero-cyan guard. */
function oklchOf(hex: string): { hue: number; chroma: number } {
	const [r, g, b] = rgbOf(hex).map((value) =>
		value <= 0.03928 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4)
	);
	const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
	const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
	const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
	const a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
	const bAxis = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
	let hue = (Math.atan2(bAxis, a) * 180) / Math.PI;
	if (hue < 0) hue += 360;
	return { hue, chroma: Math.sqrt(a * a + bAxis * bAxis) };
}

/** Straight-line RGB distance between two #RRGGBB colours. */
function rgbDistance(a: string, b: string): number {
	const left = rgbOf(a);
	const right = rgbOf(b);
	return Math.sqrt(left.reduce((sum, value, index) => sum + (value - right[index]) ** 2, 0)) * 255;
}

/** Text-bearing tokens that sit on background, active line, and selection surfaces. */
const TEXT_TOKENS = [
	'foreground',
	'comment',
	'punctuation',
	'property',
	'string',
	'number',
	'literal',
	'keyword',
	'type',
	'variable',
	'operator'
] as const;

/** Core JSON/YAML roles that must stay visibly distinct from each other. */
const CORE_TOKENS = ['property', 'string', 'number', 'literal', 'keyword'] as const;

/** MIT holder named in each adapted palette's attribution. */
const ADAPTATION_HOLDERS: Record<string, string> = {
	'tokyo-night': 'Enkia',
	monokai: 'Microsoft',
	'catppuccin-latte': 'Catppuccin',
	'catppuccin-frappe': 'Catppuccin',
	'catppuccin-mocha': 'Catppuccin',
	dracula: 'Dracula Theme',
	'github-light': 'Primer',
	'github-dark': 'Primer',
	'vscode-dark-plus': 'Microsoft',
	'vscode-light-plus': 'Microsoft',
	'vscode-dark-modern': 'Microsoft',
	'vscode-light-modern': 'Microsoft'
};

describe('editor palette registry', () => {
	it('registers the fifteen presets in picker order, grouped originals, dark, light', () => {
		expect(EDITOR_PALETTES.map((palette) => palette.id)).toEqual([
			'violet-oasis',
			'github-light-plus',
			'github-dark-plus',
			'tokyo-night',
			'monokai',
			'catppuccin-frappe',
			'catppuccin-mocha',
			'dracula',
			'github-dark',
			'vscode-dark-modern',
			'vscode-dark-plus',
			'catppuccin-latte',
			'github-light',
			'vscode-light-modern',
			'vscode-light-plus'
		]);
		expect(EDITOR_PALETTE_SECTIONS.map((section) => [section.id, section.label])).toEqual([
			['application', 'Application'],
			['original', 'Originals'],
			['dark', 'Dark adaptations'],
			['light', 'Light adaptations']
		]);
		expect(
			EDITOR_PALETTE_SECTIONS.map((section) => section.options.map((option) => option.value))
		).toEqual([
			['follow'],
			['violet-oasis', 'github-light-plus', 'github-dark-plus'],
			[
				'tokyo-night',
				'monokai',
				'catppuccin-frappe',
				'catppuccin-mocha',
				'dracula',
				'github-dark',
				'vscode-dark-modern',
				'vscode-dark-plus'
			],
			['catppuccin-latte', 'github-light', 'vscode-light-modern', 'vscode-light-plus']
		]);
		expect(EDITOR_PALETTE_OPTIONS.map((option) => option.value)).toEqual([
			'follow',
			...EDITOR_PALETTES.map((palette) => palette.id)
		]);
	});

	it('labels the originals as originals and names every adapted palette plainly', () => {
		expect(editorPaletteById('violet-oasis')).toMatchObject({
			label: 'Violet Oasis',
			mode: 'dark',
			origin: 'original'
		});
		expect(editorPaletteById('github-light-plus')).toMatchObject({
			label: 'GitHub-inspired Light Plus',
			mode: 'light',
			origin: 'original'
		});
		expect(editorPaletteById('github-dark-plus')).toMatchObject({
			label: 'GitHub-inspired Dark Plus',
			mode: 'dark',
			origin: 'original'
		});
		for (const palette of EDITOR_PALETTES) {
			expect(palette.label.toLowerCase(), palette.id).not.toContain('viow');
			expect(palette.attribution, palette.id).not.toContain('Viow');
			if (palette.origin === 'adaptation') {
				expect(palette.attribution, palette.id).toContain('MIT License');
				expect(palette.attribution, palette.id).toContain(ADAPTATION_HOLDERS[palette.id]);
			} else {
				expect(palette.attribution, palette.id).toContain('Original palette created for this app');
			}
		}
		expect(editorPaletteById('github-light-plus')?.attribution).toContain(
			'Not a Primer or GitHub theme'
		);
		expect(editorPaletteById('github-dark-plus')?.attribution).toContain(
			'Not a Primer or GitHub theme'
		);
	});

	it('gives every palette exactly the shared token set as uppercase hex', () => {
		for (const palette of EDITOR_PALETTES) {
			expect(Object.keys(palette.tokens).sort(), palette.id).toEqual(
				[...EDITOR_PALETTE_TOKEN_NAMES].sort()
			);
			for (const token of EDITOR_PALETTE_TOKEN_NAMES) {
				expect(palette.tokens[token], `${palette.id} ${token}`).toMatch(/^#[0-9A-F]{6}$/);
			}
			// The declared mode matches the background luminance.
			const backgroundLuminance = luminance(palette.tokens.background);
			if (palette.mode === 'dark') expect(backgroundLuminance, palette.id).toBeLessThan(0.2);
			else expect(backgroundLuminance, palette.id).toBeGreaterThan(0.6);
		}
	});

	it('keeps every palette colour outside the banned cyan hue bands', () => {
		for (const palette of EDITOR_PALETTES) {
			for (const [token, value] of Object.entries(palette.tokens)) {
				const hsl = hslOf(value);
				expect(
					hsl.hue >= 165 && hsl.hue <= 205 && hsl.saturation >= 0.15,
					`${palette.id} ${token} ${value} HSL ${hsl.hue.toFixed(1)}`
				).toBe(false);
				const oklch = oklchOf(value);
				expect(
					oklch.hue >= 172 && oklch.hue <= 238 && oklch.chroma >= 0.05,
					`${palette.id} ${token} ${value} OKLCH ${oklch.hue.toFixed(1)}`
				).toBe(false);
			}
		}
	});

	it('keeps text readable on the background, active line, selection, and find-match surfaces', () => {
		for (const palette of EDITOR_PALETTES) {
			const tokens: EditorPaletteTokens = palette.tokens;
			for (const token of TEXT_TOKENS) {
				expect(
					contrast(tokens[token], tokens.background),
					`${palette.id} ${token} on background`
				).toBeGreaterThanOrEqual(4.5);
				expect(
					contrast(tokens[token], tokens.activeLineBackground),
					`${palette.id} ${token} on active line`
				).toBeGreaterThanOrEqual(4.5);
				expect(
					contrast(tokens[token], tokens.selectionBackground),
					`${palette.id} ${token} on selection`
				).toBeGreaterThanOrEqual(4.5);
			}
			expect(
				contrast(tokens.gutterForeground, tokens.gutterBackground),
				`${palette.id} gutter`
			).toBeGreaterThanOrEqual(4.5);
			expect(
				contrast(tokens.foreground, tokens.surface),
				`${palette.id} foreground on surface`
			).toBeGreaterThanOrEqual(4.5);
			expect(
				contrast(tokens.findMatchForeground, tokens.findMatchBackground),
				`${palette.id} find match`
			).toBeGreaterThanOrEqual(4.5);
			expect(
				contrast(tokens.caret, tokens.background),
				`${palette.id} caret`
			).toBeGreaterThanOrEqual(3);
			expect(
				contrast(tokens.error, tokens.background),
				`${palette.id} error`
			).toBeGreaterThanOrEqual(3);
			// Selection and the active line stay visible against the background.
			expect(
				contrast(tokens.selectionBackground, tokens.background),
				`${palette.id} selection visible`
			).toBeGreaterThanOrEqual(1.2);
			expect(
				contrast(tokens.activeLineBackground, tokens.background),
				`${palette.id} active visible`
			).toBeGreaterThanOrEqual(1.05);
		}
	});

	it('keeps the core JSON/YAML syntax roles visibly distinct in every palette', () => {
		for (const palette of EDITOR_PALETTES) {
			for (let i = 0; i < CORE_TOKENS.length; i += 1) {
				for (let j = i + 1; j < CORE_TOKENS.length; j += 1) {
					const a = CORE_TOKENS[i];
					const b = CORE_TOKENS[j];
					expect(
						rgbDistance(palette.tokens[a], palette.tokens[b]),
						`${palette.id} ${a}/${b}`
					).toBeGreaterThanOrEqual(40);
				}
			}
		}
	});

	it('carries background, property, string, number, and keyword swatches per option', () => {
		for (const option of EDITOR_PALETTE_OPTIONS) {
			expect(
				option.swatches.map((swatch) => swatch.name),
				option.value
			).toEqual(['Background', 'Property', 'String', 'Number', 'Keyword']);
			if (option.palette) {
				expect(
					option.swatches.map((swatch) => swatch.value),
					option.value
				).toEqual([
					option.palette.tokens.background,
					option.palette.tokens.property,
					option.palette.tokens.string,
					option.palette.tokens.number,
					option.palette.tokens.keyword
				]);
				expect(option.mode, option.value).toBe(option.palette.mode);
			} else {
				expect(option.value).toBe('follow');
				expect(option.mode).toBeNull();
			}
		}
		expect(editorPaletteOption('bogus').value).toBe('follow');
		expect(editorPaletteOption(null).value).toBe('follow');
		expect(editorPaletteOption('dracula').label).toBe('Dracula');
	});
});

describe('editor palette preference and resolution', () => {
	afterEach(() => localStorage.clear());

	it('recognizes follow and registered ids only', () => {
		expect(isEditorPalettePreference('follow')).toBe(true);
		expect(isEditorPalettePreference('violet-oasis')).toBe(true);
		expect(isEditorPalettePreference('vscode-dark-plus')).toBe(true);
		expect(isEditorPalettePreference('bogus')).toBe(false);
		expect(isEditorPalettePreference(null)).toBe(false);
		expect(isEditorPalettePreference(42)).toBe(false);
	});

	it('persists the preference and defaults unknown values to follow', () => {
		expect(EDITOR_PALETTE_STORAGE_KEY).toBe('vaelstan:sample-workspace:editor-palette:v1');
		expect(EDITOR_PALETTE_FOLLOW).toBe('follow');
		expect(readEditorPalettePreference()).toBe('follow');
		storeEditorPalettePreference('catppuccin-mocha');
		expect(readEditorPalettePreference()).toBe('catppuccin-mocha');
		localStorage.setItem(EDITOR_PALETTE_STORAGE_KEY, 'bogus');
		expect(readEditorPalettePreference()).toBe('follow');
		storeEditorPalettePreference('bogus');
		expect(localStorage.getItem(EDITOR_PALETTE_STORAGE_KEY)).toBe('follow');
	});

	it('applies a chosen palette under ordinary application themes', () => {
		expect(resolveEffectiveEditorPalette('follow', 'obsidian-amethyst')).toEqual({
			palette: null,
			forcedReason: null
		});
		const dracula = editorPaletteById('dracula');
		expect(resolveEffectiveEditorPalette('dracula', 'obsidian-amethyst')).toEqual({
			palette: dracula,
			forcedReason: null
		});
		expect(resolveEffectiveEditorPalette('dracula', 'alabaster-amethyst')).toEqual({
			palette: dracula,
			forcedReason: null
		});
		expect(resolveEffectiveEditorPalette('bogus', 'obsidian-amethyst')).toEqual({
			palette: null,
			forcedReason: null
		});
	});

	it('forces application colours under high-contrast themes and forced colors, keeping the choice', () => {
		expect(isHighContrastAppTheme('high-contrast-dark')).toBe(true);
		expect(isHighContrastAppTheme('high-contrast-light')).toBe(true);
		expect(isHighContrastAppTheme('obsidian-amethyst')).toBe(false);
		expect(isHighContrastAppTheme(null)).toBe(false);
		expect(resolveEffectiveEditorPalette('dracula', 'high-contrast-dark')).toEqual({
			palette: null,
			forcedReason: 'high-contrast'
		});
		expect(resolveEffectiveEditorPalette('catppuccin-latte', 'high-contrast-light')).toEqual({
			palette: null,
			forcedReason: 'high-contrast'
		});
		expect(resolveEffectiveEditorPalette('violet-oasis', 'obsidian-amethyst', true)).toEqual({
			palette: null,
			forcedReason: 'forced-colors'
		});
		// Follow under an override is still just follow, with no override note.
		expect(resolveEffectiveEditorPalette('follow', 'high-contrast-dark', true)).toEqual({
			palette: null,
			forcedReason: null
		});
	});

	it('scopes palette colours as editor CSS variables in token order', () => {
		const violet = editorPaletteById('violet-oasis');
		if (!violet) throw new Error('violet-oasis missing');
		const variables = editorPaletteCssVariables(violet);
		expect(Object.keys(variables)).toHaveLength(EDITOR_PALETTE_TOKEN_NAMES.length);
		expect(editorPaletteCssVar('gutterBackground')).toBe('--vael-editor-gutter-background');
		expect(editorPaletteCssVar('activeLineBackground')).toBe(
			'--vael-editor-active-line-background'
		);
		expect(variables['--vael-editor-background']).toBe(violet.tokens.background);
		expect(variables['--vael-editor-string']).toBe(violet.tokens.string);
		expect(variables['--vael-editor-selection-background']).toBe(violet.tokens.selectionBackground);
	});

	it('builds Monaco themes with the shared roles for JSON and YAML tokens', () => {
		const dracula = editorPaletteById('dracula');
		const latte = editorPaletteById('catppuccin-latte');
		if (!dracula || !latte) throw new Error('palette missing');
		const theme = editorPaletteMonacoTheme(dracula);
		expect(theme.base).toBe('vs-dark');
		expect(editorPaletteMonacoTheme(latte).base).toBe('vs');
		const rule = (token: string) => theme.rules.find((entry) => entry.token === token);
		// Bare hex (no leading mark), straight from the palette tokens.
		expect(rule('string.key')?.foreground).toBe(dracula.tokens.property.slice(1));
		// Exact language scopes Monaco actually emits (its base
		// themes define these tokens, and the longest scope wins).
		expect(rule('string.key.json')?.foreground).toBe(dracula.tokens.property.slice(1));
		expect(rule('string.value.json')?.foreground).toBe(dracula.tokens.string.slice(1));
		expect(rule('number.json')?.foreground).toBe(dracula.tokens.number.slice(1));
		expect(rule('type.yaml')?.foreground).toBe(dracula.tokens.property.slice(1));
		expect(rule('string.yaml')?.foreground).toBe(dracula.tokens.string.slice(1));
		expect(rule('keyword.yaml')?.foreground).toBe(dracula.tokens.keyword.slice(1));
		expect(rule('comment.yaml')?.foreground).toBe(dracula.tokens.comment.slice(1));
		expect(rule('string.value')?.foreground).toBe(dracula.tokens.string.slice(1));
		expect(rule('string')?.foreground).toBe(dracula.tokens.string.slice(1));
		expect(rule('number')?.foreground).toBe(dracula.tokens.number.slice(1));
		expect(rule('keyword.json')?.foreground).toBe(dracula.tokens.literal.slice(1));
		expect(rule('keyword')?.foreground).toBe(dracula.tokens.keyword.slice(1));
		expect(rule('type')?.foreground).toBe(dracula.tokens.property.slice(1));
		expect(rule('comment')).toMatchObject({
			foreground: dracula.tokens.comment.slice(1),
			fontStyle: 'italic'
		});
		expect(theme.colors['editor.background']).toBe(dracula.tokens.background);
		expect(theme.colors['editorCursor.foreground']).toBe(dracula.tokens.caret);
		expect(theme.colors['editor.selectionBackground']).toBe(dracula.tokens.selectionBackground);
		expect(theme.colors['editor.lineHighlightBackground']).toBe(
			dracula.tokens.activeLineBackground
		);
		expect(theme.colors['editor.findMatchBackground']).toBe(dracula.tokens.findMatchBackground);
		expect(theme.colors['editor.findMatchForeground']).toBe(dracula.tokens.findMatchForeground);
		expect(theme.colors['editorGutter.background']).toBe(dracula.tokens.gutterBackground);
		expect(theme.colors['editorWidget.background']).toBe(dracula.tokens.surface);
	});

	it('renders the follow sample through application variables', () => {
		expect(editorSampleTokens(null)).toBe(FOLLOW_EDITOR_SAMPLE_TOKENS);
		expect(FOLLOW_EDITOR_SAMPLE_TOKENS.background).toBe('var(--vael-bg-surface)');
		expect(FOLLOW_EDITOR_SAMPLE_TOKENS.string).toBe('var(--vael-chart-2)');
		const dracula = editorPaletteById('dracula');
		if (!dracula) throw new Error('dracula missing');
		expect(editorSampleTokens(dracula)).toBe(dracula.tokens);
	});
});

describe('christmas follow paper recipe', () => {
	it('registers a follow recipe only for winter-yuletide, never as a stored preset', () => {
		expect(Object.keys(FOLLOW_EDITOR_PALETTES_BY_THEME)).toEqual(['winter-yuletide']);
		const paper = followEditorPaletteForTheme('winter-yuletide');
		if (!paper) throw new Error('christmas follow paper missing');
		expect(paper.id).toBe('christmas-paper-follow');
		expect(paper.mode).toBe('light');
		expect(followEditorPaletteForTheme('shades-of-jade')).toBeUndefined();
		expect(followEditorPaletteForTheme('system')).toBeUndefined();
		expect(followEditorPaletteForTheme(null)).toBeUndefined();
		// Derived follow colour, not a picker preset or stored preference.
		expect(EDITOR_PALETTES.some((palette) => palette.id === paper.id)).toBe(false);
		expect(isEditorPalettePreference(paper.id)).toBe(false);
		expect(EDITOR_PALETTE_OPTIONS.some((option) => option.value === paper.id)).toBe(false);
	});

	it('keeps the paper recipe inside the same hex, hue, contrast, and distinctness matrix', () => {
		const paper = followEditorPaletteForTheme('winter-yuletide');
		if (!paper) throw new Error('christmas follow paper missing');
		const tokens = paper.tokens;
		expect(Object.keys(tokens).sort()).toEqual([...EDITOR_PALETTE_TOKEN_NAMES].sort());
		for (const token of EDITOR_PALETTE_TOKEN_NAMES) {
			expect(tokens[token], token).toMatch(/^#[0-9A-F]{6}$/);
			const hsl = hslOf(tokens[token]);
			expect(hsl.hue >= 165 && hsl.hue <= 205 && hsl.saturation >= 0.15, token).toBe(false);
			const oklch = oklchOf(tokens[token]);
			expect(oklch.hue >= 172 && oklch.hue <= 238 && oklch.chroma >= 0.05, token).toBe(false);
		}
		expect(luminance(tokens.background)).toBeGreaterThan(0.6);
		for (const token of TEXT_TOKENS) {
			expect(
				contrast(tokens[token], tokens.background),
				`${token} on background`
			).toBeGreaterThanOrEqual(4.5);
			expect(
				contrast(tokens[token], tokens.activeLineBackground),
				`${token} on active line`
			).toBeGreaterThanOrEqual(4.5);
			expect(
				contrast(tokens[token], tokens.selectionBackground),
				`${token} on selection`
			).toBeGreaterThanOrEqual(4.5);
		}
		expect(contrast(tokens.gutterForeground, tokens.gutterBackground)).toBeGreaterThanOrEqual(4.5);
		expect(contrast(tokens.foreground, tokens.surface)).toBeGreaterThanOrEqual(4.5);
		expect(contrast(tokens.findMatchForeground, tokens.findMatchBackground)).toBeGreaterThanOrEqual(
			4.5
		);
		expect(contrast(tokens.caret, tokens.background)).toBeGreaterThanOrEqual(3);
		expect(contrast(tokens.error, tokens.background)).toBeGreaterThanOrEqual(3);
		expect(contrast(tokens.selectionBackground, tokens.background)).toBeGreaterThanOrEqual(1.2);
		expect(contrast(tokens.activeLineBackground, tokens.background)).toBeGreaterThanOrEqual(1.05);
		for (let i = 0; i < CORE_TOKENS.length; i += 1) {
			for (let j = i + 1; j < CORE_TOKENS.length; j += 1) {
				expect(
					rgbDistance(tokens[CORE_TOKENS[i]], tokens[CORE_TOKENS[j]]),
					`${CORE_TOKENS[i]}/${CORE_TOKENS[j]}`
				).toBeGreaterThanOrEqual(40);
			}
		}
	});

	it('applies automatically under Follow + Christmas in both engines, never over an explicit choice', () => {
		const paper = followEditorPaletteForTheme('winter-yuletide');
		if (!paper) throw new Error('christmas follow paper missing');
		// Follow under Christmas resolves to the paper recipe.
		expect(resolveEffectiveEditorPaletteForTheme('follow', 'winter-yuletide')).toEqual({
			palette: paper,
			forcedReason: null
		});
		// Both engines consume the same palette object.
		expect(editorPaletteCssVariables(paper)['--vael-editor-background']).toBe(
			paper.tokens.background
		);
		expect(editorPaletteMonacoTheme(paper).colors['editor.background']).toBe(
			paper.tokens.background
		);
		expect(editorPaletteMonacoTheme(paper).base).toBe('vs');
		expect(editorSampleTokens(paper)).toBe(paper.tokens);
		// Follow under ordinary themes stays token-driven (null = CSS vars).
		expect(resolveEffectiveEditorPaletteForTheme('follow', 'shades-of-jade')).toEqual({
			palette: null,
			forcedReason: null
		});
		// An explicit preset is never repainted by the follow recipe.
		const dracula = editorPaletteById('dracula');
		expect(resolveEffectiveEditorPaletteForTheme('dracula', 'winter-yuletide').palette).toBe(
			dracula
		);
		// High-contrast and forced-colors overrides still force app tokens.
		expect(resolveEffectiveEditorPaletteForTheme('dracula', 'high-contrast-dark')).toEqual({
			palette: null,
			forcedReason: 'high-contrast'
		});
		// Forced colors suppress the follow recipe too (app tokens render).
		expect(resolveEffectiveEditorPaletteForTheme('follow', 'winter-yuletide', true)).toEqual({
			palette: null,
			forcedReason: null
		});
	});
});
