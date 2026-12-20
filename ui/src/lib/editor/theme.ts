/**
 * Independent editor syntax palettes for CodeMirror and Monaco.
 *
 * This registry is deliberately independent of the 31-token
 * application theme schema (`--vael-*` in `vaelstan-themes`):
 * an editor palette carries its own editor surfaces (background,
 * gutter, active line, selection, caret, find-match) and its own
 * syntax token colours, so choosing one never changes the
 * application theme, density, or motion. The palette data
 * lives in `palettes.json` next to this module; every colour there
 * is validated by `tests/editor-palettes.test.ts` for the
 * zero-cyan hue guard (HSL and OKLCH bands) and for text contrast
 * on the editor background, active line, selection, and find-match
 * surfaces. Palette colours are runtime data imported from JSON,
 * never literals in TypeScript source.
 *
 * A preference is either `follow` (the default: CodeMirror reads
 * the application `--vael-*` tokens through CSS variables, Monaco
 * resolves them at runtime) or one palette id from the registry.
 * Switching a palette never remounts an editor: CodeMirror colours
 * are CSS-variable references scoped to the editor surface element,
 * and Monaco simply redefines its theme. Drafts, caret, selection,
 * and undo history are therefore preserved.
 *
 * Two overrides force the application colours whatever the chosen
 * palette is, mirroring how whole-theme art is suppressed: a
 * high-contrast application theme, and forced-colors mode. The stored
 * preference is kept untouched and applies again once the override lifts.
 *
 * Follow is theme-aware: most application themes resolve follow through
 * the live `--vael-*` tokens, but a whole theme may define its own
 * follow recipe in `follow-palettes.json` (Christmas follows to a
 * candlelit paper editor in both engines). An explicit palette choice
 * is never repainted by the follow recipe.
 *
 * Origination is recorded per palette. Adaptations reuse MIT
 * licensed upstream palettes with the attribution carried in the
 * registry (and shown in the picker); originals are this app's own
 * work. The original dark violet palette evokes only a publicly
 * described mood and copies no third-party theme file, name, or
 * mapping.
 */
import palettesData from './palettes.json';
import followPalettesData from './follow-palettes.json';

/** One editor colour role, shared by both engines and the sample. */
export type EditorPaletteTokenName =
	| 'background'
	| 'foreground'
	| 'surface'
	| 'gutterBackground'
	| 'gutterForeground'
	| 'activeLineBackground'
	| 'selectionBackground'
	| 'caret'
	| 'findMatchBackground'
	| 'findMatchForeground'
	| 'comment'
	| 'punctuation'
	| 'property'
	| 'string'
	| 'number'
	| 'literal'
	| 'keyword'
	| 'type'
	| 'variable'
	| 'operator'
	| 'error';

/** Every token name, in registry order. */
export const EDITOR_PALETTE_TOKEN_NAMES: readonly EditorPaletteTokenName[] = [
	'background',
	'foreground',
	'surface',
	'gutterBackground',
	'gutterForeground',
	'activeLineBackground',
	'selectionBackground',
	'caret',
	'findMatchBackground',
	'findMatchForeground',
	'comment',
	'punctuation',
	'property',
	'string',
	'number',
	'literal',
	'keyword',
	'type',
	'variable',
	'operator',
	'error'
];

/** The complete token set of one editor palette. */
export type EditorPaletteTokens = Record<EditorPaletteTokenName, string>;

/** Whether a palette was created here or adapted from an MIT upstream. */
export type EditorPaletteOrigin = 'original' | 'adaptation';

/** Picker grouping for a palette. */
export type EditorPaletteGroupId = 'original' | 'dark' | 'light';

/** One registered editor palette (registry entry, independent of the app themes). */
export interface EditorPalette {
	id: string;
	label: string;
	mode: 'dark' | 'light';
	group: EditorPaletteGroupId;
	origin: EditorPaletteOrigin;
	/** Licence / origination note shown in the picker and shipped in the registry. */
	attribution: string;
	tokens: EditorPaletteTokens;
}

interface RawPaletteEntry {
	id: string;
	label: string;
	mode: 'dark' | 'light';
	group: EditorPaletteGroupId;
	origin: EditorPaletteOrigin;
	attribution: string;
	tokens: EditorPaletteTokens;
}

/** Preference value meaning "use the application theme tokens". */
export const EDITOR_PALETTE_FOLLOW = 'follow';

/** An editor palette preference: `follow` or a registered palette id. */
export type EditorPalettePreference = string;

/** localStorage key for the editor palette preference. */
export const EDITOR_PALETTE_STORAGE_KEY = 'vaelstan:sample-workspace:editor-palette:v1';

const rawPalettes = palettesData as unknown as { version: number; palettes: RawPaletteEntry[] };

const rawFollowPalettes = followPalettesData as unknown as {
	version: number;
	byTheme: Record<string, RawPaletteEntry>;
};

/**
 * Per-theme follow recipes keyed by application theme ID. These are
 * derived colours for the follow preference only — never stored presets
 * and never picker options.
 */
export const FOLLOW_EDITOR_PALETTES_BY_THEME: Readonly<Record<string, EditorPalette>> =
	rawFollowPalettes.byTheme;

/** The follow recipe a whole theme defines for itself, if any. */
export function followEditorPaletteForTheme(
	themeId: string | null | undefined
): EditorPalette | undefined {
	return themeId ? FOLLOW_EDITOR_PALETTES_BY_THEME[themeId] : undefined;
}

/** All registered editor palettes, in picker order. */
export const EDITOR_PALETTES: readonly EditorPalette[] = rawPalettes.palettes;

/** One picker option: the follow preference, or one registered palette. */
export interface EditorPaletteOption {
	/** Preference value stored for this option (`follow` or a palette id). */
	value: string;
	label: string;
	mode: 'dark' | 'light' | null;
	group: string;
	/** The palette, or null for the follow-application option. */
	palette: EditorPalette | null;
	attribution: string;
	/** Named swatches for the picker row (colours, CSS variables for follow). */
	swatches: { name: string; value: string }[];
	/** Extra search terms (labels, ids, group names, accent-folded spellings). */
	keywords: string[];
}

/** One picker section. */
export interface EditorPaletteSection {
	id: string;
	label: string;
	options: EditorPaletteOption[];
}

/**
 * Token colours for the follow-application sample, expressed
 * through the same application variables the editors fall back to,
 * so the sample shows the live application colours.
 */
export const FOLLOW_EDITOR_SAMPLE_TOKENS: EditorPaletteTokens = {
	background: 'var(--vael-bg-surface)',
	foreground: 'var(--vael-text-primary)',
	surface: 'var(--vael-bg-elevated)',
	gutterBackground: 'var(--vael-bg-sunken)',
	gutterForeground: 'var(--vael-text-muted)',
	activeLineBackground: 'color-mix(in srgb, var(--vael-accent-tint) 35%, transparent)',
	selectionBackground: 'var(--vael-accent-tint)',
	caret: 'var(--vael-accent-text)',
	findMatchBackground: 'var(--vael-chart-1)',
	findMatchForeground: 'var(--vael-text-primary)',
	comment: 'var(--vael-text-muted)',
	punctuation: 'var(--vael-text-muted)',
	property: 'var(--vael-text-primary)',
	string: 'var(--vael-chart-2)',
	number: 'var(--vael-chart-1)',
	literal: 'var(--vael-chart-5)',
	keyword: 'var(--vael-chart-5)',
	type: 'var(--vael-chart-3)',
	variable: 'var(--vael-text-primary)',
	operator: 'var(--vael-text-secondary)',
	error: 'var(--vael-status-danger)'
};

/** Fold accents and case so search finds a label by its plain spelling. */
function searchWords(text: string): string {
	return text.toLowerCase().replace(/é/g, 'e');
}

function paletteOption(palette: EditorPalette): EditorPaletteOption {
	const tokens = palette.tokens;
	return {
		value: palette.id,
		label: palette.label,
		mode: palette.mode,
		group: palette.group,
		palette,
		attribution: palette.attribution,
		swatches: [
			{ name: 'Background', value: tokens.background },
			{ name: 'Property', value: tokens.property },
			{ name: 'String', value: tokens.string },
			{ name: 'Number', value: tokens.number },
			{ name: 'Keyword', value: tokens.keyword }
		],
		keywords: [
			palette.label,
			searchWords(palette.label),
			palette.id,
			palette.mode,
			palette.group,
			palette.origin
		]
	};
}

/** The follow-application picker option. */
export const FOLLOW_EDITOR_PALETTE_OPTION: EditorPaletteOption = {
	value: EDITOR_PALETTE_FOLLOW,
	label: 'Follow application',
	mode: null,
	group: 'application',
	palette: null,
	attribution:
		'Uses the colours of the current application theme in both editors. High-contrast application themes and forced colors always resolve this way.',
	swatches: [
		{ name: 'Background', value: FOLLOW_EDITOR_SAMPLE_TOKENS.background },
		{ name: 'Property', value: FOLLOW_EDITOR_SAMPLE_TOKENS.property },
		{ name: 'String', value: FOLLOW_EDITOR_SAMPLE_TOKENS.string },
		{ name: 'Number', value: FOLLOW_EDITOR_SAMPLE_TOKENS.number },
		{ name: 'Keyword', value: FOLLOW_EDITOR_SAMPLE_TOKENS.keyword }
	],
	keywords: ['follow application', 'app', 'application', 'theme', 'default', 'system']
};

/** All picker options: follow first, then the registry order. */
export const EDITOR_PALETTE_OPTIONS: EditorPaletteOption[] = [
	FOLLOW_EDITOR_PALETTE_OPTION,
	...EDITOR_PALETTES.map(paletteOption)
];

/** Picker sections in display order. */
export const EDITOR_PALETTE_SECTIONS: EditorPaletteSection[] = [
	{ id: 'application', label: 'Application', options: [FOLLOW_EDITOR_PALETTE_OPTION] },
	{
		id: 'original',
		label: 'Originals',
		options: EDITOR_PALETTES.filter((palette) => palette.group === 'original').map(paletteOption)
	},
	{
		id: 'dark',
		label: 'Dark adaptations',
		options: EDITOR_PALETTES.filter((palette) => palette.group === 'dark').map(paletteOption)
	},
	{
		id: 'light',
		label: 'Light adaptations',
		options: EDITOR_PALETTES.filter((palette) => palette.group === 'light').map(paletteOption)
	}
];

/** Look up a registered palette by id, or undefined for follow/unknown ids. */
export function editorPaletteById(id: string | null | undefined): EditorPalette | undefined {
	return EDITOR_PALETTES.find((palette) => palette.id === id);
}

/** Look up a picker option by preference value, falling back to follow. */
export function editorPaletteOption(value: string | null | undefined): EditorPaletteOption {
	return (
		EDITOR_PALETTE_OPTIONS.find((option) => option.value === value) ?? FOLLOW_EDITOR_PALETTE_OPTION
	);
}

/** Whether a value names the follow preference or a registered palette. */
export function isEditorPalettePreference(value: unknown): value is EditorPalettePreference {
	return (
		value === EDITOR_PALETTE_FOLLOW ||
		(typeof value === 'string' && EDITOR_PALETTES.some((palette) => palette.id === value))
	);
}

/** Read the stored editor palette preference. Defaults to follow. Never throws. */
export function readEditorPalettePreference(): EditorPalettePreference {
	try {
		const stored = localStorage.getItem(EDITOR_PALETTE_STORAGE_KEY);
		return isEditorPalettePreference(stored) ? stored : EDITOR_PALETTE_FOLLOW;
	} catch {
		return EDITOR_PALETTE_FOLLOW;
	}
}

/** Persist the editor palette preference for the next load. Never throws. */
export function storeEditorPalettePreference(preference: EditorPalettePreference): void {
	try {
		localStorage.setItem(
			EDITOR_PALETTE_STORAGE_KEY,
			isEditorPalettePreference(preference) ? preference : EDITOR_PALETTE_FOLLOW
		);
	} catch {
		// Private mode or full storage: the live choice still applies.
	}
}

/** Whether a resolved application theme id is a high-contrast theme. */
export function isHighContrastAppTheme(appThemeId: string | null | undefined): boolean {
	return typeof appThemeId === 'string' && appThemeId.startsWith('high-contrast-');
}

/** Why an explicit palette choice is overridden by the application colours. */
export type EditorPaletteOverrideReason = 'high-contrast' | 'forced-colors';

/** The palette an editor should actually render right now. */
export interface EffectiveEditorPalette {
	/** The palette to render, or null to follow the application tokens. */
	palette: EditorPalette | null;
	/** Set only when a chosen palette is overridden (preference kept, not applied). */
	forcedReason: EditorPaletteOverrideReason | null;
}

/**
 * Resolve a stored preference against the live application state.
 * A high-contrast application theme or forced-colors mode forces
 * the application editor colours (the stored choice is untouched);
 * otherwise a registered palette applies, and follow stays follow.
 * `appThemeId` is the resolved application theme id (the `system`
 * preference resolved to its dark or light pair by the caller).
 */
export function resolveEffectiveEditorPalette(
	preference: EditorPalettePreference,
	appThemeId: string | null | undefined,
	forcedColors = false
): EffectiveEditorPalette {
	const palette = editorPaletteById(preference);
	if (!palette) return { palette: null, forcedReason: null };
	if (forcedColors) return { palette: null, forcedReason: 'forced-colors' };
	if (isHighContrastAppTheme(appThemeId)) return { palette: null, forcedReason: 'high-contrast' };
	return { palette, forcedReason: null };
}

/**
 * The palette an editor renders for a stored preference under a given
 * application theme, including the theme's own follow recipe: an
 * explicit palette always wins; high-contrast and forced-colors force
 * the application tokens; otherwise follow resolves to the theme's
 * follow recipe when it defines one (Christmas paper), else to the
 * live application tokens (`palette: null`).
 */
export function resolveEffectiveEditorPaletteForTheme(
	preference: EditorPalettePreference,
	appThemeId: string | null | undefined,
	forcedColors = false
): EffectiveEditorPalette {
	const resolved = resolveEffectiveEditorPalette(preference, appThemeId, forcedColors);
	if (resolved.palette !== null || resolved.forcedReason !== null || forcedColors) return resolved;
	const follow = followEditorPaletteForTheme(appThemeId);
	return follow ? { palette: follow, forcedReason: null } : resolved;
}

/** CSS custom property name an editor token is scoped under on the editor surface. */
export function editorPaletteCssVar(token: EditorPaletteTokenName): string {
	return `--vael-editor-${token.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`;
}

/**
 * CSS variables defining a palette on an element, in token order.
 * CodeMirror and the textarea fallback read these variables (with
 * application-token fallbacks), so applying or removing them
 * restyles the editor without remounting it.
 */
export function editorPaletteCssVariables(palette: EditorPalette): Record<string, string> {
	const variables: Record<string, string> = {};
	for (const token of EDITOR_PALETTE_TOKEN_NAMES) {
		variables[editorPaletteCssVar(token)] = palette.tokens[token];
	}
	return variables;
}

/** Token colours to render in the live sample for an effective palette. */
export function editorSampleTokens(palette: EditorPalette | null): EditorPaletteTokens {
	return palette ? palette.tokens : FOLLOW_EDITOR_SAMPLE_TOKENS;
}

/** One Monaco theme token rule (bare hex foreground, Monaco style). */
export interface MonacoTokenRule {
	token: string;
	foreground: string;
	fontStyle?: string;
}

/** A Monaco standalone theme definition built from a palette. */
export interface MonacoPaletteTheme {
	base: 'vs' | 'vs-dark';
	inherit: true;
	rules: MonacoTokenRule[];
	colors: Record<string, string>;
}

/**
 * Build the Monaco theme data for a palette. Monaco token scopes
 * differ per language: JSON keys arrive as string.key tokens and
 * JSON booleans/null as keyword.json, while YAML keys arrive as
 * type tokens and YAML booleans/null as keyword tokens, so the
 * rules name those scopes explicitly and map them onto the shared
 * palette roles. The JavaScript/TypeScript tokenizers suffix
 * every scope with `.ts` or `.js` (TSX files tokenize as
 * TypeScript, JSX as JavaScript), so their keyword, string,
 * number, comment, type, and delimiter scopes are named at full
 * specificity too; without them the inherited base theme's own
 * colours would leak through. Colours are the palette hex values
 * without the leading mark, as Monaco expects.
 */
export function editorPaletteMonacoTheme(palette: EditorPalette): MonacoPaletteTheme {
	const tokens = palette.tokens;
	const bare = (hex: string): string => hex.replace(/^#/, '');
	return {
		base: palette.mode === 'dark' ? 'vs-dark' : 'vs',
		inherit: true,
		// Generic rules first, then the exact JSON/YAML token names:
		// Monaco's base themes define exact `*.json`/`*.yaml` rules,
		// and the longest matching token scope wins, so the shared
		// roles must be named at full specificity to take effect.
		rules: [
			{ token: 'comment', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'string.key', foreground: bare(tokens.property) },
			{ token: 'string.value', foreground: bare(tokens.string) },
			{ token: 'string', foreground: bare(tokens.string) },
			{ token: 'string.escape', foreground: bare(tokens.string) },
			{ token: 'string.invalid', foreground: bare(tokens.error) },
			{ token: 'number', foreground: bare(tokens.number) },
			{ token: 'number.float', foreground: bare(tokens.number) },
			{ token: 'number.hex', foreground: bare(tokens.number) },
			{ token: 'number.octal', foreground: bare(tokens.number) },
			{ token: 'number.binary', foreground: bare(tokens.number) },
			{ token: 'keyword.json', foreground: bare(tokens.literal) },
			{ token: 'keyword', foreground: bare(tokens.keyword) },
			{ token: 'type', foreground: bare(tokens.property) },
			{ token: 'type.identifier', foreground: bare(tokens.type) },
			{ token: 'tag', foreground: bare(tokens.type) },
			{ token: 'namespace', foreground: bare(tokens.type) },
			{ token: 'operators', foreground: bare(tokens.operator) },
			{ token: 'operator', foreground: bare(tokens.operator) },
			{ token: 'delimiter', foreground: bare(tokens.punctuation) },
			{ token: 'punctuation', foreground: bare(tokens.punctuation) },
			{ token: 'variable', foreground: bare(tokens.variable) },
			{ token: 'meta', foreground: bare(tokens.keyword) },
			{ token: 'invalid', foreground: bare(tokens.error) },
			{ token: 'string.key.json', foreground: bare(tokens.property) },
			{ token: 'string.value.json', foreground: bare(tokens.string) },
			{ token: 'number.json', foreground: bare(tokens.number) },
			{ token: 'comment.line.json', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'comment.block.json', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'delimiter.bracket.json', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.array.json', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.colon.json', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.comma.json', foreground: bare(tokens.punctuation) },
			{ token: 'string.yaml', foreground: bare(tokens.string) },
			{ token: 'string.escape.yaml', foreground: bare(tokens.string) },
			{ token: 'string.invalid.yaml', foreground: bare(tokens.error) },
			{ token: 'type.yaml', foreground: bare(tokens.property) },
			{ token: 'keyword.yaml', foreground: bare(tokens.keyword) },
			{ token: 'number.yaml', foreground: bare(tokens.number) },
			{ token: 'number.float.yaml', foreground: bare(tokens.number) },
			{ token: 'number.octal.yaml', foreground: bare(tokens.number) },
			{ token: 'number.hex.yaml', foreground: bare(tokens.number) },
			{ token: 'number.date.yaml', foreground: bare(tokens.number) },
			{ token: 'number.infinity.yaml', foreground: bare(tokens.number) },
			{ token: 'number.nan.yaml', foreground: bare(tokens.number) },
			{ token: 'comment.yaml', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'delimiter.bracket.yaml', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.square.yaml', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.comma.yaml', foreground: bare(tokens.punctuation) },
			{ token: 'operators.yaml', foreground: bare(tokens.operator) },
			{ token: 'tag.yaml', foreground: bare(tokens.type) },
			{ token: 'namespace.yaml', foreground: bare(tokens.type) },
			{ token: 'keyword.ts', foreground: bare(tokens.keyword) },
			{ token: 'keyword.other.ts', foreground: bare(tokens.keyword) },
			{ token: 'string.ts', foreground: bare(tokens.string) },
			{ token: 'string.escape.ts', foreground: bare(tokens.string) },
			{ token: 'string.escape.invalid.ts', foreground: bare(tokens.error) },
			{ token: 'string.invalid.ts', foreground: bare(tokens.error) },
			{ token: 'number.ts', foreground: bare(tokens.number) },
			{ token: 'number.float.ts', foreground: bare(tokens.number) },
			{ token: 'number.hex.ts', foreground: bare(tokens.number) },
			{ token: 'number.octal.ts', foreground: bare(tokens.number) },
			{ token: 'number.binary.ts', foreground: bare(tokens.number) },
			{ token: 'comment.ts', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'comment.doc.ts', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'type.identifier.ts', foreground: bare(tokens.type) },
			{ token: 'identifier.ts', foreground: bare(tokens.variable) },
			{ token: 'delimiter.ts', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.bracket.ts', foreground: bare(tokens.punctuation) },
			{ token: 'regexp.ts', foreground: bare(tokens.string) },
			{ token: 'regexp.escape.ts', foreground: bare(tokens.string) },
			{ token: 'regexp.escape.control.ts', foreground: bare(tokens.string) },
			{ token: 'regexp.invalid.ts', foreground: bare(tokens.error) },
			{ token: 'keyword.js', foreground: bare(tokens.keyword) },
			{ token: 'keyword.other.js', foreground: bare(tokens.keyword) },
			{ token: 'string.js', foreground: bare(tokens.string) },
			{ token: 'string.escape.js', foreground: bare(tokens.string) },
			{ token: 'string.escape.invalid.js', foreground: bare(tokens.error) },
			{ token: 'string.invalid.js', foreground: bare(tokens.error) },
			{ token: 'number.js', foreground: bare(tokens.number) },
			{ token: 'number.float.js', foreground: bare(tokens.number) },
			{ token: 'number.hex.js', foreground: bare(tokens.number) },
			{ token: 'number.octal.js', foreground: bare(tokens.number) },
			{ token: 'number.binary.js', foreground: bare(tokens.number) },
			{ token: 'comment.js', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'comment.doc.js', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'type.identifier.js', foreground: bare(tokens.type) },
			{ token: 'identifier.js', foreground: bare(tokens.variable) },
			{ token: 'delimiter.js', foreground: bare(tokens.punctuation) },
			{ token: 'delimiter.bracket.js', foreground: bare(tokens.punctuation) },
			{ token: 'regexp.js', foreground: bare(tokens.string) },
			{ token: 'regexp.escape.js', foreground: bare(tokens.string) },
			{ token: 'regexp.escape.control.js', foreground: bare(tokens.string) },
			{ token: 'regexp.invalid.js', foreground: bare(tokens.error) },
			{ token: 'keyword.go', foreground: bare(tokens.keyword) },
			{ token: 'string.go', foreground: bare(tokens.string) },
			{ token: 'string.escape.go', foreground: bare(tokens.string) },
			{ token: 'string.escape.invalid.go', foreground: bare(tokens.error) },
			{ token: 'string.invalid.go', foreground: bare(tokens.error) },
			{ token: 'number.go', foreground: bare(tokens.number) },
			{ token: 'number.float.go', foreground: bare(tokens.number) },
			{ token: 'number.hex.go', foreground: bare(tokens.number) },
			{ token: 'number.octal.go', foreground: bare(tokens.number) },
			{ token: 'number.binary.go', foreground: bare(tokens.number) },
			{ token: 'comment.go', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'comment.doc.go', foreground: bare(tokens.comment), fontStyle: 'italic' },
			{ token: 'annotation.go', foreground: bare(tokens.type) },
			{ token: 'delimiter.go', foreground: bare(tokens.punctuation) }
		],
		colors: {
			'editor.background': tokens.background,
			'editor.foreground': tokens.foreground,
			'editorCursor.foreground': tokens.caret,
			'editor.lineHighlightBackground': tokens.activeLineBackground,
			'editor.selectionBackground': tokens.selectionBackground,
			'editor.inactiveSelectionBackground': tokens.selectionBackground,
			'editor.findMatchBackground': tokens.findMatchBackground,
			'editor.findMatchForeground': tokens.findMatchForeground,
			'editor.findMatchBorder': tokens.findMatchBackground,
			'editor.findRangeHighlightBackground': tokens.activeLineBackground,
			'editorLineNumber.foreground': tokens.gutterForeground,
			'editorLineNumber.activeForeground': tokens.foreground,
			'editorGutter.background': tokens.gutterBackground,
			'editorWidget.background': tokens.surface,
			'editorWidget.foreground': tokens.foreground,
			'editorWidget.border': tokens.gutterBackground,
			'editorSuggestWidget.background': tokens.surface,
			'editorSuggestWidget.foreground': tokens.foreground,
			'editorSuggestWidget.selectedBackground': tokens.selectionBackground,
			'editorSuggestWidget.selectedForeground': tokens.foreground,
			// Selected-row match highlight must also clear 4.5:1 on
			// the selection background; the property role is
			// validated against editor background, active line,
			// and selection colours in the palette tests.
			'editorSuggestWidget.focusHighlightForeground': tokens.property,
			'editorSuggestWidget.highlightForeground': tokens.property,
			'editorHoverWidget.background': tokens.surface,
			'editorHoverWidget.foreground': tokens.foreground,
			'editorError.foreground': tokens.error,
			'editorWarning.foreground': tokens.number,
			'editorInfo.foreground': tokens.type,
			'editorMarkerNavigationError.background': tokens.error,
			'editorMarkerNavigationWarning.background': tokens.number,
			'editorMarkerNavigationInfo.background': tokens.type
		}
	};
}
