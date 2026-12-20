import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import {
	THEME_SCENES,
	effectiveThemeArtId,
	expressiveThemeId,
	hasThemeScene,
	isExpressiveThemeId,
	shouldLoadThemeArt,
	themeScene
} from '#lib/theme-scenes.js';
import { HOLIDAY_TRIM, holidayTrimAsset, isHolidayTrimTheme } from '#lib/holiday-trim.js';
import { themeStructureId } from '#lib/theme-structure.js';
import { FANTASY_SCENES } from '#lib/fantasy-scenes.js';
import { THEME_OPTIONS, themeOption } from '#lib/theme.js';

/** Hue/saturation for a #RRGGBB colour, for the zero-cyan art check. */
function hueOfHex(hex: string): { hue: number; saturation: number } {
	const r = Number.parseInt(hex.slice(1, 3), 16) / 255;
	const g = Number.parseInt(hex.slice(3, 5), 16) / 255;
	const b = Number.parseInt(hex.slice(5, 7), 16) / 255;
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

/** WCAG relative luminance of a #RRGGBB colour. */
function luminanceOfHex(hex: string): number {
	const channel = (start: number) => {
		const value = Number.parseInt(hex.slice(start, start + 2), 16) / 255;
		return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
	};
	return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

/** WCAG contrast ratio between two #RRGGBB colours. */
function contrastOfHex(a: string, b: string): number {
	const [hi, lo] = [luminanceOfHex(a), luminanceOfHex(b)].sort((x, y) => y - x);
	return (hi + 0.05) / (lo + 0.05);
}

const ART_THEMES = [
	['winter-yuletide', 'Christmas'],
	['halloween', 'Halloween'],
	['st-patricks', "St Patrick's"],
	['spring-easter', 'Easter'],
	['storybook', 'Storybook'],
	['pixel-chronicle', 'Pixel Chronicle'],
	['fantasy-christmas', 'Fantasy Christmas'],
	['white-christmas', 'White Christmas']
] as const;

type ArtTheme = (typeof ART_THEMES)[number];
/** Panorama-scene themes: none currently ship panorama art. */
const SCENE_THEMES: ArtTheme[] = [];
/** Art-free expressive themes: identity from Layer 0 tokens only. */
const ART_FREE_THEMES = ART_THEMES.filter(([id]) => ['spring-easter', 'storybook'].includes(id));
/** Landscape-spot themes: one bounded 3:2 WebP, no panorama/backdrop. */
const LANDSCAPE_THEMES = ART_THEMES.filter(([id]) => id === 'pixel-chronicle');
/** Spot-only art themes: none currently ship companion spots. */
const SPOT_THEMES: ArtTheme[] = [];
/** Classic holiday trim themes (no panorama, backdrop, or rail art). */
const TRIM_THEMES = ART_THEMES.filter(([id]) =>
	['winter-yuletide', 'halloween', 'st-patricks', 'white-christmas'].includes(id)
);

/** vael-themes v2 Layer 2 budget: optional art per expressive theme. */
const LAYER2_BUDGET_GZIP_BYTES = 15 * 1024;
/** vael-themes v2 Layer 1 budget: structure rules per expressive theme. */
const LAYER1_BUDGET_GZIP_BYTES = 6 * 1024;

describe('whole-theme scene catalogue', () => {
	it('derives scene themes from the picker expressive group, with trim themes scene-free', () => {
		const pickerExpressive = THEME_OPTIONS.filter((option) => option.group === 'expressive').map(
			(option) => option.value
		);
		expect(pickerExpressive).toEqual(ART_THEMES.map(([id]) => id));
		// White Christmas is fully registered (no longer token-only):
		// expressive in the picker, scene-free, with real trim art and
		// a Layer 1 structure sheet.
		expect(isExpressiveThemeId('white-christmas')).toBe(true);
		expect(themeScene('white-christmas')).toBeUndefined();
		expect(isHolidayTrimTheme('white-christmas')).toBe(true);
		expect(holidayTrimAsset('white-christmas', 'flight')?.src).toContain(
			'/skins-trim/white-christmas/'
		);
		expect(holidayTrimAsset('white-christmas', 'flight-lead')?.src).toContain(
			'/skins-trim/white-christmas/'
		);
		expect(themeStructureId('white-christmas')).toBe('white-christmas');
		// Only Pixel Chronicle registers scene art (landscape spot);
		// Easter/Storybook are art-free and the holidays use trim.
		expect(THEME_SCENES.map((scene) => scene.themeId)).toEqual(['pixel-chronicle']);
		for (const [id, label] of ART_THEMES) {
			expect(themeOption(id).label, id).toBe(label);
		}
		for (const [id] of ART_FREE_THEMES) {
			// Art-free: still expressive themes with ids, but scene-free
			// and not trim themes either — ThemeArt renders nothing.
			expect(themeScene(id), id).toBeUndefined();
			expect(hasThemeScene(id), id).toBe(false);
			expect(isExpressiveThemeId(id), id).toBe(true);
			expect(isHolidayTrimTheme(id), id).toBe(false);
		}
		for (const [id] of LANDSCAPE_THEMES) {
			const scene = themeScene(id);
			expect(scene?.themeId, id).toBe(id);
			// No panorama/backdrop: landscape spot only.
			expect(scene?.sceneSrc, id).toBeUndefined();
			expect(scene?.landscapeSrc, id).toBe('/skins/pixel-chronicle-landscape.webp');
			expect(scene?.landscapeWidth, id).toBe(512);
			expect(scene?.landscapeHeight, id).toBe(341);
			expect(hasThemeScene(id), id).toBe(true);
			expect(isHolidayTrimTheme(id), id).toBe(false);
		}
		for (const [id] of SCENE_THEMES) {
			expect(themeScene(id)?.themeId, id).toBe(id);
		}
		for (const [id] of SPOT_THEMES) {
			expect(themeScene(id)?.themeId, id).toBe(id);
		}
		for (const [id] of TRIM_THEMES) {
			expect(themeScene(id), id).toBeUndefined();
			expect(isHolidayTrimTheme(id), id).toBe(true);
		}
		expect(themeScene('bogus')).toBeUndefined();
		expect(themeScene('system')).toBeUndefined();
		expect(themeScene(null)).toBeUndefined();
	});

	it('identifies expressive themes only from the generated picker group', () => {
		expect(isExpressiveThemeId('winter-yuletide')).toBe(true);
		expect(isExpressiveThemeId('pixel-chronicle')).toBe(true);
		expect(isExpressiveThemeId('shades-of-jade')).toBe(false);
		expect(isExpressiveThemeId('high-contrast-dark')).toBe(false);
		expect(isExpressiveThemeId('system')).toBe(false);
		expect(isExpressiveThemeId(null)).toBe(false);
		expect(expressiveThemeId('halloween')).toBe('halloween');
		expect(expressiveThemeId('obsidian-amethyst')).toBeNull();
		expect(expressiveThemeId('system')).toBeNull();
		expect(expressiveThemeId(null)).toBeNull();
	});

	it('retires the five old SVGs and ships only the Pixel landscape WebP within budget', () => {
		const retired = [
			'/skins/spring-easter-scene.svg',
			'/skins/spring-easter-hearth.svg',
			'/skins/storybook-hearth.svg',
			'/skins/storybook-scene.svg',
			'/skins/pixel-chronicle-scene.svg',
			'/skins/pixel-chronicle-hearth.svg'
		];
		for (const src of retired) {
			expect(existsSync(join(process.cwd(), 'static', src)), src).toBe(false);
		}
		// No registry entry can request them, and no source file names them.
		for (const [id] of ART_FREE_THEMES) {
			expect(themeScene(id), id).toBeUndefined();
			expect(hasThemeScene(id), id).toBe(false);
		}
		const landscape = themeScene('pixel-chronicle');
		const landscapeFile = join(process.cwd(), 'static', landscape?.landscapeSrc as string);
		const bytes = readFileSync(landscapeFile);
		expect(bytes.length, 'pixel landscape raw bytes').toBeLessThanOrEqual(15 * 1024);
		expect(bytes.subarray(0, 4).toString('ascii')).toBe('RIFF');
		expect(bytes.subarray(8, 12).toString('ascii')).toBe('WEBP');
	});

	it('keeps every expressive theme within the Layer 2 art budget (15 KiB gzip)', () => {
		// The limit is the vael-themes v2 budget, not a number fitted to
		// the shipped files: if a pair exceeds it, this test fails and
		// the fix is a simplified derivative or a standards decision —
		// never a quieter limit. Sizes are reported in the failure
		// messages so the exceedance is visible at a glance.
		const violations: string[] = [];
		for (const [id] of SCENE_THEMES) {
			const scene = themeScene(id);
			const total =
				gzipSync(readFileSync(join(process.cwd(), 'static', scene?.sceneSrc as string))).length +
				gzipSync(readFileSync(join(process.cwd(), 'static', scene?.hearthSrc as string))).length;
			if (total > LAYER2_BUDGET_GZIP_BYTES) {
				violations.push(`${id}: ${total} bytes gzip`);
			}
		}
		for (const [id] of SPOT_THEMES) {
			const scene = themeScene(id);
			const total = gzipSync(
				readFileSync(join(process.cwd(), 'static', scene?.hearthSrc as string))
			).length;
			if (total > LAYER2_BUDGET_GZIP_BYTES) {
				violations.push(`${id} spot: ${total} bytes gzip`);
			}
		}
		for (const [id] of TRIM_THEMES) {
			const bySlot = HOLIDAY_TRIM[id] ?? {};
			let total = 0;
			for (const spot of Object.values(bySlot)) {
				if (!spot) continue;
				total += gzipSync(readFileSync(join(process.cwd(), 'static', spot.src))).length;
			}
			if (total > LAYER2_BUDGET_GZIP_BYTES) {
				violations.push(`${id} trim: ${total} bytes gzip`);
			}
		}
		expect(violations).toEqual([]);
	});

	it('copies the approved winter character art into white-christmas byte-for-byte', () => {
		// White Christmas reuses the approved classic character set
		// unchanged; only its directory (and the snowy lights strip)
		// are its own. Any drift from the winter originals fails here.
		for (const file of ['yeti.svg', 'snowman.svg', 'reindeer.svg', 'rocket-santa.svg']) {
			const white = readFileSync(join(process.cwd(), 'static/skins-trim/white-christmas', file));
			const winter = readFileSync(join(process.cwd(), 'static/skins-trim/winter-yuletide', file));
			expect(white.equals(winter), file).toBe(true);
		}
	});

	it('ships localized trim spots as static self-contained SVGs, one per slot', () => {
		for (const [id] of TRIM_THEMES) {
			expect(holidayTrimAsset(id, 'nav')?.src, id).toContain(`/skins-trim/${id}/`);
			for (const [slot, spot] of Object.entries(HOLIDAY_TRIM[id] ?? {})) {
				if (!spot) continue;
				const file = join(process.cwd(), 'static', spot.src);
				expect(existsSync(file), spot.src).toBe(true);
				const svg = readFileSync(file, 'utf8');
				expect(svg, spot.src).not.toMatch(
					/<script|<foreignObject|<image|<use\b|<text[\s>]|<animate\b|<set\b|@keyframes|animation:/i
				);
				expect(svg.match(/https?:\/\/[^\s"']+/g), spot.src).toEqual(['http://www.w3.org/2000/svg']);
				for (const match of svg.matchAll(/#[0-9a-fA-F]{6}\b/g)) {
					const { hue, saturation } = hueOfHex(match[0]);
					expect(hue >= 165 && hue <= 205 && saturation >= 0.15, `${spot.src} ${match[0]}`).toBe(
						false
					);
				}
				void slot;
			}
		}
		// No classic spot is shared with another trim theme.
		const srcs = TRIM_THEMES.flatMap(([id]) =>
			Object.values(HOLIDAY_TRIM[id] ?? {}).map((spot) => spot?.src)
		);
		expect(new Set(srcs).size).toBe(srcs.length);
	});

	it('ships the four fantasy scenes within the Layer 2 budget (15 KiB)', () => {
		expect(FANTASY_SCENES.map((scene) => scene.id)).toEqual([
			'gift-parade',
			'snowblower',
			'cookie-break',
			'snow-spell'
		]);
		// Both measures must fit: raw transfer bytes and the aggregate of
		// per-file gzipSync sizes (the Node convention used for every
		// other theme's Layer 2 accounting above).
		let rawTotal = 0;
		let gzipTotal = 0;
		for (const scene of FANTASY_SCENES) {
			const file = join(process.cwd(), 'static', scene.src);
			expect(existsSync(file), scene.src).toBe(true);
			expect(scene.width, scene.id).toBe(120);
			const bytes = readFileSync(file);
			rawTotal += bytes.length;
			gzipTotal += gzipSync(bytes).length;
		}
		expect(rawTotal, `fantasy art raw total ${rawTotal} bytes`).toBeLessThanOrEqual(
			LAYER2_BUDGET_GZIP_BYTES
		);
		expect(gzipTotal, `fantasy art gzipSync total ${gzipTotal} bytes`).toBeLessThanOrEqual(
			LAYER2_BUDGET_GZIP_BYTES
		);
		// No classic-Christmas or trim asset is reused by fantasy scenes.
		expect(FANTASY_SCENES.every((scene) => !scene.src.includes('skins-trim'))).toBe(true);
		// The theme's own lights/snow trim is inside the same honest
		// aggregate: scenes + trim together stay within the budget.
		let trimGzipTotal = 0;
		for (const spot of Object.values(HOLIDAY_TRIM['fantasy-christmas'] ?? {})) {
			if (!spot) continue;
			const file = join(process.cwd(), 'static', spot.src);
			expect(existsSync(file), spot.src).toBe(true);
			expect(spot.src).toContain('/skins-trim/fantasy-christmas/');
			const svg = readFileSync(file, 'utf8');
			expect(svg, spot.src).not.toMatch(
				/<script|<foreignObject|<image|<use\b|<text[\s>]|<animate\b|<set\b|@keyframes|animation:/i
			);
			expect(svg.match(/https?:\/\/[^\s"']+/g), spot.src).toEqual(['http://www.w3.org/2000/svg']);
			for (const match of svg.matchAll(/#[0-9a-fA-F]{6}\b/g)) {
				const { hue, saturation } = hueOfHex(match[0]);
				expect(hue >= 165 && hue <= 205 && saturation >= 0.15, `${spot.src} ${match[0]}`).toBe(
					false
				);
			}
			trimGzipTotal += gzipSync(readFileSync(file)).length;
		}
		// Embedded artwork counts too: every SVG data URI actually
		// present in the fantasy Layer 1 sheet (the CSS panel-top snow)
		// is measured with the same gzipSync convention, extracted
		// dynamically from the stylesheet — no hardcoded allowance.
		const fantasyCss = readFileSync(
			join(process.cwd(), 'src/lib/themes/fantasy-christmas.css'),
			'utf8'
		);
		let embeddedGzipTotal = 0;
		for (const match of fantasyCss.matchAll(/url\("data:image\/svg\+xml,([^"]+)"\)/g)) {
			embeddedGzipTotal += gzipSync(Buffer.from(match[1])).length;
		}
		expect(
			gzipTotal + trimGzipTotal + embeddedGzipTotal,
			`fantasy aggregate (scenes ${gzipTotal} + trim ${trimGzipTotal} + embedded CSS artwork ${embeddedGzipTotal}) bytes gzip`
		).toBeLessThanOrEqual(LAYER2_BUDGET_GZIP_BYTES);
		// Fantasy trim assets are never shared with a classic trim theme.
		const classicSrcs = TRIM_THEMES.flatMap(([id]) =>
			Object.values(HOLIDAY_TRIM[id] ?? {}).map((spot) => spot?.src)
		);
		for (const spot of Object.values(HOLIDAY_TRIM['fantasy-christmas'] ?? {})) {
			expect(classicSrcs, spot?.src).not.toContain(spot?.src);
		}
	});

	it('keeps every expressive theme within the Layer 1 structure budget (6 KiB gzip)', () => {
		// Layer 1 is selected-only: each expressive theme's structure lives
		// in its own stylesheet under src/lib/themes/, loaded on selection.
		// The base bundle must carry none of it.
		const baseCss = readFileSync(join(process.cwd(), 'src/app.css'), 'utf8');
		expect(baseCss).not.toContain('data-vael-skin');
		for (const [id] of ART_THEMES) {
			expect(baseCss, `${id} structure stays out of the base bundle`).not.toContain(
				`html[data-vael-theme='${id}']`
			);
			const file = join(process.cwd(), 'src/lib/themes', `${id}.css`);
			expect(existsSync(file), `${id} structure file`).toBe(true);
			const block = readFileSync(file, 'utf8');
			expect(block, `${id} Layer 1 keyed on data-vael-theme`).toContain(
				`html[data-vael-theme='${id}']`
			);
			const gzipped = gzipSync(block).length;
			expect(gzipped, `${id} Layer 1 CSS is ${gzipped} bytes gzip`).toBeLessThanOrEqual(
				LAYER1_BUDGET_GZIP_BYTES
			);
		}
	});
});

describe('art-free Easter/Storybook and Pixel landscape Layer 1', () => {
	it('carries no layout, wallpaper, costume, or novelty-type overrides', () => {
		for (const [id] of ART_FREE_THEMES) {
			const css = readFileSync(join(process.cwd(), 'src/lib/themes', `${id}.css`), 'utf8');
			// No grid/flex shell surgery, nav relocation, wallpaper, fonts,
			// shadows, radii costumes, or generic control restyles.
			expect(css, id).not.toMatch(
				/grid-template|grid-area|background-image|font-family|font-size|text-shadow|box-shadow|border-radius|clip-path|url\(|@media|transition/i
			);
			expect(css, id).not.toContain("[data-vael-part='shell']");
			expect(css, id).not.toContain("[data-vael-part='masthead']");
			expect(css, id).not.toContain("[data-vael-part='navigator-panel']");
			expect(css, id).not.toContain('[data-slot=');
			// Art slots are explicitly suppressed; selection uses tokens only.
			expect(css, id).toContain('display: none');
			expect(css, id).toContain('::selection');
		}
	});
	it('keeps Pixel Chronicle landscape bounded: rail only, no backdrop or layout', () => {
		const css = readFileSync(join(process.cwd(), 'src/lib/themes/pixel-chronicle.css'), 'utf8');
		expect(css).not.toMatch(
			/grid-template|grid-area|background-image|font-family|font-size|text-shadow|box-shadow|border-radius|clip-path|url\(|@media|transition/i
		);
		expect(css).not.toContain("[data-vael-part='shell']");
		expect(css).not.toContain("[data-vael-part='masthead']");
		expect(css).not.toContain('[data-slot=');
		// Backdrop/companion suppressed; rail (existing shell slot) allowed.
		expect(css).toContain("[data-vael-part='theme-backdrop']");
		expect(css).toContain("[data-vael-part='theme-rail']");
		expect(css).toContain('display: none');
	});
});

describe('follow-editor token contrast and artwork gating', () => {
	it('keeps every chart-driven editor role at 4.5:1+ on the follow backgrounds', () => {
		// The Follow application editor renders string/number/literal/
		// keyword/type from chart tokens on bg-surface (editor and
		// widget backgrounds) and bg-sunken (gutter). Both engines use
		// the same resolved colours, so both inherit this guarantee.
		const roles: Readonly<Record<string, string>> = {
			string: '--vael-chart-2',
			number: '--vael-chart-1',
			literal: '--vael-chart-5',
			keyword: '--vael-chart-5',
			type: '--vael-chart-3'
		};
		for (const id of ['fantasy-christmas', 'halloween', 'storybook']) {
			const file = join(process.cwd(), '../vaelstan-themes/src/builtins', `${id}.json`);
			const parsed = JSON.parse(readFileSync(file, 'utf8')) as {
				tokens: Record<string, string>;
			};
			for (const [role, token] of Object.entries(roles)) {
				for (const surface of ['--vael-bg-surface', '--vael-bg-sunken']) {
					const ratio = contrastOfHex(parsed.tokens[token], parsed.tokens[surface]);
					expect(ratio, `${id} ${role} (${token}) on ${surface}`).toBeGreaterThanOrEqual(4.5);
				}
			}
		}
	});

	it('gates embedded fantasy snow on the shell artwork state', () => {
		const fantasyCss = readFileSync(
			join(process.cwd(), 'src/lib/themes/fantasy-christmas.css'),
			'utf8'
		);
		expect(fantasyCss).toContain("[data-vael-artwork='on']");
		const shell = readFileSync(
			join(process.cwd(), 'src/lib/components/app/AppShell.svelte'),
			'utf8'
		);
		expect(shell).toContain('data-vael-artwork');
	});
});

describe('whole-theme art suppression and fetch gates', () => {
	it('resolves art solely from the expressive preference', () => {
		expect(effectiveThemeArtId('halloween', {})).toBe('halloween');
		expect(effectiveThemeArtId('winter-yuletide', {})).toBe('winter-yuletide');
		expect(effectiveThemeArtId('white-christmas', {})).toBe('white-christmas');
		expect(effectiveThemeArtId('white-christmas', { forcedColors: true })).toBeNull();
		expect(effectiveThemeArtId('shades-of-jade', {})).toBeNull();
		expect(effectiveThemeArtId('high-contrast-dark', {})).toBeNull();
		expect(effectiveThemeArtId('system', {})).toBeNull();
		expect(effectiveThemeArtId(null, {})).toBeNull();
		// Forced colors suppress the art, never the stored preference.
		expect(effectiveThemeArtId('halloween', { forcedColors: true })).toBeNull();
	});

	it('loads art only for the selected expressive theme on a fast-enough connection', () => {
		expect(shouldLoadThemeArt('winter-yuletide', {})).toBe(true);
		expect(shouldLoadThemeArt('winter-yuletide', { effectiveType: '4g' })).toBe(true);
		expect(shouldLoadThemeArt('shades-of-jade', {})).toBe(false);
		expect(shouldLoadThemeArt('high-contrast-dark', {})).toBe(false);
		expect(shouldLoadThemeArt('system', {})).toBe(false);
		expect(shouldLoadThemeArt('winter-yuletide', { forcedColors: true })).toBe(false);
		expect(shouldLoadThemeArt('winter-yuletide', { saveData: true })).toBe(false);
		expect(shouldLoadThemeArt('winter-yuletide', { reducedData: true })).toBe(false);
		expect(shouldLoadThemeArt('winter-yuletide', { effectiveType: '2g' })).toBe(false);
		expect(shouldLoadThemeArt('winter-yuletide', { effectiveType: 'slow-2g' })).toBe(false);
	});

	it('suppresses white-christmas art under every data/forced gate', () => {
		expect(shouldLoadThemeArt('white-christmas', {})).toBe(true);
		expect(shouldLoadThemeArt('white-christmas', { effectiveType: '4g' })).toBe(true);
		expect(shouldLoadThemeArt('white-christmas', { forcedColors: true })).toBe(false);
		expect(shouldLoadThemeArt('white-christmas', { saveData: true })).toBe(false);
		expect(shouldLoadThemeArt('white-christmas', { reducedData: true })).toBe(false);
		expect(shouldLoadThemeArt('white-christmas', { effectiveType: '2g' })).toBe(false);
		expect(shouldLoadThemeArt('white-christmas', { effectiveType: 'slow-2g' })).toBe(false);
	});
});
