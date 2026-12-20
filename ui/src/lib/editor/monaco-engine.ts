/**
 * Monaco engine: explicit, lazy, desktop-only (fine pointer).
 *
 * This module is loaded with a dynamic `import()` only after the
 * user picks Monaco in the editor picker, and the picker (plus
 * `effectiveEngine`) refuses Monaco without a fine pointer — so the
 * Monaco chunk and its workers are never requested on touch.
 * `MonacoEnvironment.getWorker` is installed before the first editor
 * is created and returns real same-origin Vite worker chunks; it
 * never throws on an unknown label. The `typescript` and
 * `javascript` labels get Monaco's real TypeScript worker (the
 * module extensions `mts`/`cts` and TSX tokenize as TypeScript,
 * `mjs`/`cjs` and JSX as JavaScript — see `languages.ts`), so
 * those files are tokenized and served by the language service
 * instead of opening as plain text. No worker is fetched from
 * anywhere else, and none is requested until this engine loads.
 * Semantic diagnostics are on: sibling draft models (synced from
 * the same workspace snapshot CodeMirror uses) let cross-file
 * imports resolve in this worker too.
 *
 * Schema intelligence runs on the main thread through the same
 * in-process services as CodeMirror (see `monaco-adapter.ts`);
 * Monaco's built-in worker-based JSON features are switched off so
 * markers, suggestions, and hovers have a single source. Theming
 * either follows the application (`--vael-*` values resolved at
 * runtime via `getComputedStyle`, re-applied on theme attribute
 * changes) or uses an independent editor palette from the shared
 * registry (`theme.ts`), applied by redefining the Monaco theme.
 * Both paths only redefine the theme, so document, caret,
 * selection, focus, and undo survive every switch.
 * Models for files opened in this engine are cached (text,
 * caret, and undo survive file switches within this engine);
 * sibling-only intelligence models are reconciled to the bounded
 * snapshot on every sync (see `#syncSiblingModels`).
 * `resetDocument` swaps in a fresh model so discarded edits
 * cannot be undone back.
 */
import * as monaco from 'monaco-editor';
import EditorWorker from 'monaco-editor/editor/editor.worker?worker';
import JsonWorker from 'monaco-editor/language/json/json.worker?worker';
import TsWorker from 'monaco-editor/language/typescript/ts.worker?worker';
import { bindMonacoValidation, registerMonacoSchemaProviders } from './monaco-adapter.js';
import { indentOptionsForPath, monacoLanguageIdForPath } from './languages.js';
import {
	boundSnapshot,
	isJsTsPath,
	MAX_TS_FILE_CHARS,
	modelsToEvict,
	siblingModelsToDispose
} from './ts-bounds.js';
import { documentUriForPath, schemaFormatForPath } from './schema.js';
import { editorPaletteMonacoTheme, type EditorPalette } from './theme.js';
import type { SchemaProviders } from './schema-service.js';
import { clampOffset, type EditorCallbacks, type EditorHandle } from './types.js';

const MARKER_OWNER = 'workspace-schema';

/**
 * Theme names are unique per effective palette (and per follow
 * re-application): Monaco ignores a `setTheme` call naming the
 * theme an editor already uses, even after `defineTheme` replaced
 * its data under that name, so a live palette switch must present
 * a new theme name to take effect without remounting.
 */
let followThemeSerial = 0;
function themeNameFor(palette: EditorPalette | null): string {
	return palette ? `vael-workspace-${palette.id}` : `vael-workspace-follow-${++followThemeSerial}`;
}

let environmentInstalled = false;
let providersRegistered = false;
let providerDisposables: monaco.IDisposable[] = [];

function installWorkerEnvironment(): void {
	if (environmentInstalled) return;
	environmentInstalled = true;
	const target = self as unknown as {
		MonacoEnvironment?: { getWorker: (id: string, label: string) => Worker };
	};
	target.MonacoEnvironment = {
		getWorker(_id: string, label: string): Worker {
			if (label === 'json') return new JsonWorker();
			if (label === 'typescript' || label === 'javascript') return new TsWorker();
			return new EditorWorker();
		}
	};
}

/**
 * Turn on Monaco's full TypeScript diagnostics over the shared
 * workspace snapshot: syntax and semantic validation both run in
 * the bundled same-origin TS worker. Cross-file imports resolve
 * because the engine keeps a model for every JS/TS-family draft
 * (see `#syncSiblingModels`), and bundler module resolution makes
 * `./lib/storage.js` find `src/lib/storage.ts` just like the
 * CodeMirror worker service. Suggestion diagnostics stay off.
 */
function configureTypeScriptDefaults(): void {
	try {
		// monaco-editor 0.58 types `languages.typescript` as a
		// deprecated placeholder without the defaults objects; the
		// live services object is `monaco.typescript` (falling back
		// to the languages namespace on other builds). Reading the
		// placeholder silently skipped every option below, which is
		// why bundled imports were flagged for their `.ts` extensions.
		interface TsServicesLike {
			typescriptDefaults?: {
				setDiagnosticsOptions?: (options: Record<string, unknown>) => void;
				setCompilerOptions?: (options: Record<string, unknown>) => void;
				setEagerModelSync?: (enabled: boolean) => void;
			};
			javascriptDefaults?: {
				setDiagnosticsOptions?: (options: Record<string, unknown>) => void;
				setCompilerOptions?: (options: Record<string, unknown>) => void;
				setEagerModelSync?: (enabled: boolean) => void;
			};
			ScriptTarget?: { ES2022: number };
			ModuleKind?: { ESNext: number };
			ModuleResolutionKind?: { Bundler: number };
			JsxEmit?: { Preserve: number };
		}
		const candidate = monaco as unknown as {
			typescript?: TsServicesLike;
			languages?: { typescript?: TsServicesLike };
		};
		const services = candidate.typescript ?? candidate.languages?.typescript ?? {};
		const diagnostics = {
			noSemanticValidation: false,
			noSyntaxValidation: false,
			noSuggestionDiagnostics: true
		};
		services.typescriptDefaults?.setDiagnosticsOptions?.(diagnostics);
		services.javascriptDefaults?.setDiagnosticsOptions?.(diagnostics);
		// Eager sync: with lazy sync the worker can snapshot the
		// first TS model before its siblings exist and cache failed
		// module resolutions (TS2792 on bundled imports when Monaco
		// mounts at page load with a non-TS initial file).
		services.typescriptDefaults?.setEagerModelSync?.(true);
		services.javascriptDefaults?.setEagerModelSync?.(true);
		if (
			services.ScriptTarget &&
			services.ModuleKind &&
			services.ModuleResolutionKind &&
			services.JsxEmit
		) {
			const compilerOptions = {
				target: services.ScriptTarget.ES2022,
				module: services.ModuleKind.ESNext,
				moduleResolution: services.ModuleResolutionKind.Bundler,
				jsx: services.JsxEmit.Preserve,
				allowJs: true,
				checkJs: true,
				strict: false,
				noEmit: true,
				allowImportingTsExtensions: true,
				skipLibCheck: true,
				esModuleInterop: true
			};
			services.typescriptDefaults?.setCompilerOptions?.(compilerOptions);
			services.javascriptDefaults?.setCompilerOptions?.(compilerOptions);
		}
	} catch {
		// Older/leaner builds: tokenization and the worker still apply.
	}
}

let goLanguageConfigured = false;

/**
 * Register the Go language configuration Monaco's bundled tokenizer
 * ships without: line/block comments, bracket pairs, and auto-closing
 * pairs (identical to upstream Monaco's `go` configuration) plus Go
 * indentation rules — insert a level after an opening brace/bracket
 * or a trailing `:`/`(`/`[` continuation, remove one before a closer
 * or a `case`/`default` label. Syntax editing only: no Go worker,
 * service, diagnostics, or execution is registered for `go`.
 */
function configureGoLanguage(): void {
	if (goLanguageConfigured) return;
	goLanguageConfigured = true;
	try {
		monaco.languages.setLanguageConfiguration('go', {
			comments: {
				lineComment: '//',
				blockComment: ['/*', '*/']
			},
			brackets: [
				['{', '}'],
				['[', ']'],
				['(', ')']
			],
			autoClosingPairs: [
				{ open: '{', close: '}' },
				{ open: '[', close: ']' },
				{ open: '(', close: ')' },
				{ open: '`', close: '`', notIn: ['string'] },
				{ open: '"', close: '"', notIn: ['string'] },
				{ open: "'", close: "'", notIn: ['string', 'comment'] }
			],
			surroundingPairs: [
				{ open: '{', close: '}' },
				{ open: '[', close: ']' },
				{ open: '(', close: ')' },
				{ open: '`', close: '`' },
				{ open: '"', close: '"' },
				{ open: "'", close: "'" }
			],
			indentationRules: {
				increaseIndentPattern: /^.*(?:\{[^}]*$|\(.*$|\[.*$|:\s*$)/,
				decreaseIndentPattern: /^\s*(?:\)|\}|\]|case\b.*:|default\s*:)/
			},
			onEnterRules: [
				{
					beforeText: /^\s*(?:\)|\}|\])\s*$/,
					afterText: /^\s*$/,
					action: { indentAction: monaco.languages.IndentAction.Outdent }
				},
				{
					beforeText: /^.*\{\s*$|^\s*(?:case\b.*|default\s*):\s*$/,
					afterText: /^\s*$/,
					action: { indentAction: monaco.languages.IndentAction.Indent }
				},
				{
					beforeText: /^.*\{\s*$|^\s*(?:case\b.*|default\s*):\s*$/,
					afterText: /^.*\}\s*$/,
					action: { indentAction: monaco.languages.IndentAction.IndentOutdent }
				}
			]
		});
	} catch {
		// The bundled tokenizer, comments, and brackets still apply.
	}
}

/** Switch off Monaco's built-in JSON worker features (ours replace them). */
function disableBuiltinJsonFeatures(): void {
	try {
		const languages = monaco.languages as unknown as {
			json?: {
				jsonDefaults?: {
					setModeConfiguration?: (config: Record<string, unknown>) => void;
					setDiagnosticsOptions?: (options: Record<string, unknown>) => void;
				};
			};
		};
		const defaults = languages.json?.jsonDefaults;
		defaults?.setModeConfiguration?.({
			completionItems: false,
			hovers: false,
			documentHighlights: false,
			documentSymbols: false,
			diagnostics: false
		});
		defaults?.setDiagnosticsOptions?.({ validate: false });
	} catch {
		// Older/leaner builds: our providers still register alongside.
	}
}

function cssVar(name: string): string {
	return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

/** Editor font size from the `--vael-editor-font-size` theme variable. */
function editorFontSize(): number {
	const parsed = Number.parseFloat(cssVar('--vael-editor-font-size'));
	return Number.isFinite(parsed) && parsed >= 10 && parsed <= 24 ? parsed : 13;
}

/**
 * Convert a computed CSS colour to a `#rrggbb` string. Computed
 * custom properties normalize hex (including 3-digit shorthand) and
 * may arrive as `rgb(...)`; both forms convert. Never throws.
 */
function toHexColor(color: string, fallback: string): string {
	const trimmed = color.trim().toLowerCase();
	const short = trimmed.match(/^#([0-9a-f])([0-9a-f])([0-9a-f])$/);
	if (short) return `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`;
	if (/^#[0-9a-f]{6}$/.test(trimmed)) return trimmed;
	const match = trimmed.match(/rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/);
	if (match) {
		const part = (n: string) => Number.parseInt(n, 10).toString(16).padStart(2, '0');
		return `#${part(match[1])}${part(match[2])}${part(match[3])}`;
	}
	const fallbackMatch = fallback.match(/rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/);
	if (fallbackMatch) {
		const part = (n: string) => Number.parseInt(n, 10).toString(16).padStart(2, '0');
		return `#${part(fallbackMatch[1])}${part(fallbackMatch[2])}${part(fallbackMatch[3])}`;
	}
	const zero = (0).toString(16).padStart(2, '0');
	return `#${zero}${zero}${zero}`;
}

function isDarkNow(): boolean {
	const root = document.documentElement;
	const mode = root.getAttribute('data-theme');
	if (mode === 'dark' || mode === 'light') return mode === 'dark';
	return window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false;
}

/** (Re)define the workspace Monaco theme from current `--vael-*` values. */
function applyFollowMonacoTheme(themeName: string): void {
	const dark = isDarkNow();
	const background = toHexColor(cssVar('--vael-bg-surface'), 'rgb(31, 31, 36)');
	const sunken = toHexColor(cssVar('--vael-bg-sunken'), 'rgb(19, 19, 22)');
	const elevated = toHexColor(cssVar('--vael-bg-elevated'), 'rgb(38, 38, 44)');
	const foreground = toHexColor(cssVar('--vael-text-primary'), 'rgb(245, 245, 247)');
	const secondary = toHexColor(cssVar('--vael-text-secondary'), 'rgb(203, 203, 214)');
	const muted = toHexColor(cssVar('--vael-text-muted'), 'rgb(163, 163, 173)');
	const selection = toHexColor(cssVar('--vael-accent-tint'), 'rgb(43, 27, 77)');
	const cursor = toHexColor(cssVar('--vael-accent-text'), 'rgb(192, 132, 252)');
	const border = toHexColor(cssVar('--vael-border-subtle'), 'rgb(46, 46, 53)');
	const chart1 = toHexColor(cssVar('--vael-chart-1'), 'rgb(245, 158, 11)');
	const chart2 = toHexColor(cssVar('--vael-chart-2'), 'rgb(74, 222, 128)');
	const chart3 = toHexColor(cssVar('--vael-chart-3'), 'rgb(165, 180, 252)');
	const chart5 = toHexColor(cssVar('--vael-chart-5'), 'rgb(192, 132, 252)');
	const danger = toHexColor(cssVar('--vael-status-danger'), 'rgb(248, 113, 113)');
	monaco.editor.defineTheme(themeName, {
		base: dark ? 'vs-dark' : 'vs',
		inherit: true,
		// Token rule colours are bare hex (no leading '#') in Monaco.
		// Roles mirror the CodeMirror follow colours: JSON keys and
		// YAML keys use the foreground (property) colour, JSON
		// literals use the keyword colour, YAML tags use chart 3,
		// and the JavaScript/TypeScript scopes (suffixed `.ts`/`.js`
		// by Monaco's tokenizers, TSX included) use the keyword,
		// string, number, comment, and type colours at full
		// specificity so the base theme cannot leak through.
		rules: [
			{ token: 'string.key', foreground: foreground.slice(1) },
			{ token: 'string.value', foreground: chart2.slice(1) },
			{ token: 'string', foreground: chart2.slice(1) },
			{ token: 'string.escape', foreground: chart2.slice(1) },
			{ token: 'number', foreground: chart1.slice(1) },
			{ token: 'number.float', foreground: chart1.slice(1) },
			{ token: 'number.hex', foreground: chart1.slice(1) },
			{ token: 'number.octal', foreground: chart1.slice(1) },
			{ token: 'number.binary', foreground: chart1.slice(1) },
			{ token: 'keyword.json', foreground: chart5.slice(1) },
			{ token: 'keyword', foreground: chart5.slice(1) },
			{ token: 'type', foreground: foreground.slice(1) },
			{ token: 'type.identifier', foreground: chart3.slice(1) },
			{ token: 'tag', foreground: chart3.slice(1) },
			{ token: 'namespace', foreground: chart3.slice(1) },
			{ token: 'operators', foreground: secondary.slice(1) },
			{ token: 'operator', foreground: secondary.slice(1) },
			{ token: 'delimiter', foreground: muted.slice(1) },
			{ token: 'variable', foreground: foreground.slice(1) },
			{ token: 'meta', foreground: chart5.slice(1) },
			{ token: 'comment', foreground: muted.slice(1), fontStyle: 'italic' },
			// Exact JSON/YAML scopes: the base themes define these
			// tokens explicitly, and the longest scope match wins.
			{ token: 'string.key.json', foreground: foreground.slice(1) },
			{ token: 'string.value.json', foreground: chart2.slice(1) },
			{ token: 'number.json', foreground: chart1.slice(1) },
			{ token: 'string.yaml', foreground: chart2.slice(1) },
			{ token: 'type.yaml', foreground: foreground.slice(1) },
			{ token: 'keyword.yaml', foreground: chart5.slice(1) },
			{ token: 'keyword.ts', foreground: chart5.slice(1) },
			{ token: 'keyword.other.ts', foreground: chart5.slice(1) },
			{ token: 'string.ts', foreground: chart2.slice(1) },
			{ token: 'string.escape.ts', foreground: chart2.slice(1) },
			{ token: 'string.escape.invalid.ts', foreground: danger.slice(1) },
			{ token: 'string.invalid.ts', foreground: danger.slice(1) },
			{ token: 'number.ts', foreground: chart1.slice(1) },
			{ token: 'number.float.ts', foreground: chart1.slice(1) },
			{ token: 'number.hex.ts', foreground: chart1.slice(1) },
			{ token: 'number.octal.ts', foreground: chart1.slice(1) },
			{ token: 'number.binary.ts', foreground: chart1.slice(1) },
			{ token: 'comment.ts', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'comment.doc.ts', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'type.identifier.ts', foreground: chart3.slice(1) },
			{ token: 'identifier.ts', foreground: foreground.slice(1) },
			{ token: 'delimiter.ts', foreground: muted.slice(1) },
			{ token: 'delimiter.bracket.ts', foreground: muted.slice(1) },
			{ token: 'regexp.ts', foreground: chart2.slice(1) },
			{ token: 'regexp.escape.ts', foreground: chart2.slice(1) },
			{ token: 'regexp.escape.control.ts', foreground: chart2.slice(1) },
			{ token: 'regexp.invalid.ts', foreground: danger.slice(1) },
			{ token: 'keyword.js', foreground: chart5.slice(1) },
			{ token: 'keyword.other.js', foreground: chart5.slice(1) },
			{ token: 'string.js', foreground: chart2.slice(1) },
			{ token: 'string.escape.js', foreground: chart2.slice(1) },
			{ token: 'string.escape.invalid.js', foreground: danger.slice(1) },
			{ token: 'string.invalid.js', foreground: danger.slice(1) },
			{ token: 'number.js', foreground: chart1.slice(1) },
			{ token: 'number.float.js', foreground: chart1.slice(1) },
			{ token: 'number.hex.js', foreground: chart1.slice(1) },
			{ token: 'number.octal.js', foreground: chart1.slice(1) },
			{ token: 'number.binary.js', foreground: chart1.slice(1) },
			{ token: 'comment.js', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'comment.doc.js', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'type.identifier.js', foreground: chart3.slice(1) },
			{ token: 'identifier.js', foreground: foreground.slice(1) },
			{ token: 'delimiter.js', foreground: muted.slice(1) },
			{ token: 'delimiter.bracket.js', foreground: muted.slice(1) },
			{ token: 'regexp.js', foreground: chart2.slice(1) },
			{ token: 'regexp.escape.js', foreground: chart2.slice(1) },
			{ token: 'regexp.escape.control.js', foreground: chart2.slice(1) },
			{ token: 'regexp.invalid.js', foreground: danger.slice(1) },
			{ token: 'keyword.go', foreground: chart5.slice(1) },
			{ token: 'string.go', foreground: chart2.slice(1) },
			{ token: 'string.escape.go', foreground: chart2.slice(1) },
			{ token: 'string.escape.invalid.go', foreground: danger.slice(1) },
			{ token: 'string.invalid.go', foreground: danger.slice(1) },
			{ token: 'number.go', foreground: chart1.slice(1) },
			{ token: 'number.float.go', foreground: chart1.slice(1) },
			{ token: 'number.hex.go', foreground: chart1.slice(1) },
			{ token: 'number.octal.go', foreground: chart1.slice(1) },
			{ token: 'number.binary.go', foreground: chart1.slice(1) },
			{ token: 'comment.go', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'comment.doc.go', foreground: muted.slice(1), fontStyle: 'italic' },
			{ token: 'annotation.go', foreground: chart3.slice(1) },
			{ token: 'delimiter.go', foreground: muted.slice(1) }
		],
		colors: {
			'editor.background': background,
			'editor.foreground': foreground,
			'editorCursor.foreground': cursor,
			'editor.lineHighlightBackground': `${sunken}66`,
			'editor.selectionBackground': selection,
			'editorLineNumber.foreground': muted,
			'editorLineNumber.activeForeground': foreground,
			'editorIndentGuide.background1': border,
			'editorWidget.background': elevated,
			'editorWidget.foreground': foreground,
			'editorSuggestWidget.background': elevated,
			'editorSuggestWidget.foreground': foreground,
			'editorSuggestWidget.selectedBackground': selection,
			// Without explicit selected/match foregrounds Monaco
			// falls back to washed-out inheriting colours on the
			// tint (selected match measured ~1.1:1). The accent
			// text colour is the theme's text-on-tint token: it
			// marks matches on both unselected rows (widget
			// background) and the selected row (tint) — the driver
			// measures the rendered match against the actual row
			// background and requires >= 4.5:1.
			'editorSuggestWidget.selectedForeground': foreground,
			'editorSuggestWidget.focusHighlightForeground': cursor,
			'editorSuggestWidget.highlightForeground': cursor,
			'editorHoverWidget.background': elevated,
			'editorHoverWidget.foreground': foreground,
			'editorMarkerNavigationError.background': toHexColor(
				cssVar('--vael-status-danger'),
				'rgb(248, 113, 113)'
			),
			'editorGutter.background': sunken
		}
	});
	monaco.editor.setTheme(themeName);
}

/**
 * (Re)define and apply the workspace Monaco theme for an
 * effective palette: a registered palette builds its theme from
 * the shared registry, null follows the application tokens.
 * Redefining a theme never remounts the editor. Returns the
 * theme name applied, for editor creation.
 */

function applyMonacoTheme(palette: EditorPalette | null): string {
	const themeName = themeNameFor(palette);
	if (palette === null) {
		applyFollowMonacoTheme(themeName);
		return themeName;
	}
	monaco.editor.defineTheme(themeName, editorPaletteMonacoTheme(palette));
	monaco.editor.setTheme(themeName);
	return themeName;
}

export interface MonacoEngineOptions {
	host: HTMLElement;
	path: string;
	content: string;
	caretOffset: number;
	callbacks: EditorCallbacks;
	/** Effective editor palette, or null to follow the application tokens. */
	palette?: EditorPalette | null;
}

interface ModelEntry {
	model: monaco.editor.ITextModel;
	binding: monaco.IDisposable | null;
	/**
	 * True once this model has been the editor's active model.
	 * Visited models are retained (their undo stacks live there)
	 * only within the worker-visible budget — see
	 * `#enforceModelBudget`; sibling-only models are reconciled
	 * against each snapshot.
	 */
	visited: boolean;
	/** Monotonic last-used sequence for LRU budget eviction. */
	lastUsed: number;
	/**
	 * `worker`: the canonical-URI TS/JS model the language service
	 * sees. `oversized`: a plain-text editing model at a distinct
	 * URI for a JS/TS file over the size budget — the worker model
	 * is disposed, so nothing of this file is worker-visible.
	 */
	kind: 'worker' | 'oversized';
}

/** URI prefix for oversized editing models (never resolvable to a worker model). */
const OVERSIZED_URI_PREFIX = 'inmemory://vaelstan-oversized/';

/** Monaco-backed `EditorHandle` with per-path model caching. */
export class MonacoEngine implements EditorHandle {
	/** Resolves once the editor exists (or rejects if mounting failed). */
	readonly ready: Promise<void>;

	#host: HTMLElement;
	#path: string;
	#caretOffset: number;
	#callbacks: EditorCallbacks;
	#palette: EditorPalette | null;
	#editor: monaco.editor.IStandaloneCodeEditor | null = null;
	#models = new Map<string, ModelEntry>();
	/** Plain-text editing models for oversized JS/TS files (not worker-visible). */
	#oversizedModels = new Map<string, ModelEntry>();
	#modelSeq = 0;
	#providers: SchemaProviders | null = null;
	#providersPromise: Promise<SchemaProviders> | null = null;
	#suppress = false;
	#destroyed = false;
	#pendingJump: { offset: number; end: number } | null = null;
	#chain: Promise<void> = Promise.resolve();
	#observer: MutationObserver | null = null;
	#mediaQuery: MediaQueryList | null = null;
	#mediaListener: (() => void) | null = null;
	#contentListener: monaco.IDisposable | null = null;
	#cursorListener: monaco.IDisposable | null = null;

	constructor(options: MonacoEngineOptions) {
		this.#host = options.host;
		this.#path = options.path;
		this.#caretOffset = options.caretOffset;
		this.#callbacks = options.callbacks;
		this.#palette = options.palette ?? null;
		this.ready = this.#init(options.content);
	}

	async #init(content: string): Promise<void> {
		installWorkerEnvironment();
		disableBuiltinJsonFeatures();
		configureTypeScriptDefaults();
		configureGoLanguage();
		const initialTheme = applyMonacoTheme(this.#palette);
		const entry = await this.#modelFor(this.#path, content);
		if (this.#destroyed) return;
		this.#editor = monaco.editor.create(this.#host, {
			model: entry.model,
			// A palette switch that raced the mount may already
			// have defined a newer theme; creating with the theme
			// applied above is corrected by that switch's setTheme.
			theme: initialTheme,
			automaticLayout: true,
			minimap: { enabled: false },
			scrollBeyondLastLine: false,
			fontFamily: 'var(--vael-font-mono)',
			fontSize: editorFontSize(),
			lineHeight: 24,
			padding: { top: 12, bottom: 12 },
			renderLineHighlight: 'all',
			guides: { indentation: false },
			ariaLabel: `Editing ${this.#path}`,
			...indentOptionsForPath(this.#path)
		});
		this.#contentListener = this.#editor.onDidChangeModelContent(() => {
			if (this.#destroyed || this.#suppress || !this.#editor) return;
			const model = this.#editor.getModel();
			const position = this.#editor.getPosition();
			if (!model) return;
			const offset = position ? model.getOffsetAt(position) : this.#caretOffset;
			this.#caretOffset = offset;
			this.#callbacks.onContent(model.getValue(), offset);
			// Typing/pasting can cross the size budget: swap models
			// (disposing the worker mirror when oversized) before
			// the sibling sync enforces the budget.
			const activeEntry = this.#models.get(this.#path) ?? this.#oversizedModels.get(this.#path);
			if (activeEntry) this.#swapIfSizeCrossed(this.#path, activeEntry, offset);
			this.#syncSiblingModels();
		});
		this.#cursorListener = this.#editor.onDidChangeCursorSelection((event) => {
			if (this.#destroyed || this.#suppress || !this.#editor) return;
			const model = this.#editor.getModel();
			if (!model) return;
			const offset = model.getOffsetAt(event.selection.getStartPosition());
			this.#caretOffset = offset;
			this.#callbacks.onCaret(offset);
		});
		this.#observer = new MutationObserver(() => {
			// Application theme changes only restyle a following
			// editor. With a palette chosen, the page resolves
			// high-contrast/forced overrides to follow and calls
			// setPalette(null); ordinary app theme changes must
			// not wash the palette out.
			if (!this.#destroyed && this.#palette === null) {
				applyMonacoTheme(null);
				this.#editor?.updateOptions({ fontSize: editorFontSize() });
			}
		});
		this.#observer.observe(document.documentElement, {
			attributes: true,
			attributeFilter: ['data-vael-theme', 'data-theme']
		});
		this.#mediaQuery = window.matchMedia?.('(prefers-color-scheme: dark)') ?? null;
		this.#mediaListener = () => {
			if (
				!this.#destroyed &&
				this.#palette === null &&
				!document.documentElement.hasAttribute('data-theme')
			) {
				applyMonacoTheme(null);
			}
		};
		this.#mediaQuery?.addEventListener?.('change', this.#mediaListener);
		const position = entry.model.getPositionAt(
			clampOffset(this.#caretOffset, entry.model.getValueLength())
		);
		this.#editor.setPosition(position);
		this.#applyPendingJump();
	}

	async #loadProviders(): Promise<SchemaProviders> {
		this.#providersPromise ??= import('./schema-service.js').then((mod) =>
			mod.createSchemaProviders()
		);
		this.#providers = await this.#providersPromise;
		if (!providersRegistered) {
			providersRegistered = true;
			providerDisposables = [
				...registerMonacoSchemaProviders(monaco, 'json', this.#providers.json),
				...registerMonacoSchemaProviders(monaco, 'yaml', this.#providers.yaml)
			];
		}
		return this.#providers;
	}

	/**
	 * Keep one Monaco model per JS/TS-family workspace draft so the
	 * TS worker can resolve cross-file imports against current
	 * unsaved text (same snapshot CodeMirror sends its worker).
	 * Sibling values refresh on every active-model edit and every
	 * model request; creating a sibling never fires editor content
	 * callbacks because only the editor's own model is listened to.
	 * Bounded like the worker service (64 files, 256 KB each), and
	 * reconciled on every sync: sibling-only models (never the
	 * editor's active model, hence never edited, hence no undo to
	 * lose) that fall out of the bounded snapshot are disposed and
	 * recreated from the current draft on demand. Resource policy
	 * (the README promises the same bounds): at most 64 JS/TS
	 * models are ever worker-visible at once — visited models
	 * beyond the budget are evicted least-recently-used-first
	 * (their drafts live in the controller and their caret offset
	 * with it, so reopening recreates the model from the draft;
	 * only that file's Monaco undo history resets). An oversized
	 * (>256 KB) JS/TS file is edited in a separate plain-text
	 * model at a distinct URI while its worker model is disposed
	 * (see `#swapIfSizeCrossed`) — language-switching alone does
	 * not exclude a synced mirror from Monaco 0.58's TS worker.
	 * Cross-file imports of an oversized file stop resolving
	 * while it is over the limit, in both engines.
	 */
	#syncSiblingModels(): Set<string> {
		const files = this.#callbacks.getWorkspaceFiles?.();
		if (!files || this.#destroyed) return new Set();
		// Same bounded snapshot as the CodeMirror worker service:
		// active file reserved, JS/TS siblings only, 64-file cap.
		const bounded = boundSnapshot(files, this.#path);
		for (const [path, content] of Object.entries(bounded)) {
			if (path === this.#path) continue;
			const existing = this.#models.get(path);
			if (existing) {
				if (existing.model.getValue() !== content) existing.model.setValue(content);
				// Snapshot inclusion refreshes recency for visited
				// models so budget eviction prefers stale ones.
				if (existing.visited) existing.lastUsed = ++this.#modelSeq;
				continue;
			}
			const model = monaco.editor.createModel(
				content,
				monacoLanguageIdForPath(path),
				monaco.Uri.parse(documentUriForPath(path))
			);
			this.#models.set(path, {
				model,
				binding: null,
				visited: false,
				lastUsed: ++this.#modelSeq,
				kind: 'worker'
			});
		}
		// Defensive sweep: a worker model that somehow grew past
		// the size budget outside the active-edit path (programmatic
		// setValue) is swapped to an oversized editing model.
		for (const [path, entry] of [...this.#models.entries()]) {
			if (isJsTsPath(path) && entry.model.getValueLength() > MAX_TS_FILE_CHARS) {
				this.#swapIfSizeCrossed(path, entry, this.#caretOffset);
			}
		}
		const visited = new Set(
			[...this.#models.entries()].filter(([, entry]) => entry.visited).map(([path]) => path)
		);
		for (const path of siblingModelsToDispose(
			this.#models.keys(),
			Object.keys(bounded),
			visited,
			this.#path
		)) {
			this.#models.get(path)?.model.dispose();
			this.#models.delete(path);
		}
		const boundedPaths = new Set(Object.keys(bounded));
		this.#enforceModelBudget(boundedPaths);
		return boundedPaths;
	}

	/**
	 * Keep at most MAX_TS_FILES worker-visible JS/TS models:
	 * evict least-recently-used visited models (never the active
	 * one). Evicted text survives in the controller drafts and is
	 * recreated on demand; only the evicted model's undo history
	 * resets. JSON/YAML schema models are not worker-visible to
	 * the TS worker and are outside this budget.
	 */
	#enforceModelBudget(
		boundedPaths: ReadonlySet<string> = new Set(),
		protectPath: string = this.#path
	): void {
		const candidates = [...this.#models.entries()].map(([path, entry]) => {
			const language = entry.model.getLanguageId();
			return {
				path,
				lastUsed: entry.lastUsed,
				workerVisible: language === 'typescript' || language === 'javascript',
				inSnapshot: boundedPaths.has(path)
			};
		});
		for (const path of modelsToEvict(candidates, protectPath)) {
			const entry = this.#models.get(path);
			entry?.binding?.dispose();
			entry?.model.dispose();
			this.#models.delete(path);
		}
	}

	/**
	 * Move a JS/TS model across the size budget by swapping models:
	 * worker model (canonical URI, TS/JS language) <-> oversized
	 * editing model (plain text, distinct oversized URI). The old
	 * model is disposed, so Monaco 0.58's synced TS-worker mirror
	 * is really gone — language-switching alone keeps the mirror.
	 * Text comes from the outgoing model; if it was the editor's
	 * model, caret position is restored on the new one. Undo does
	 * not survive the swap (fresh model, fresh stack) — unavoidable
	 * in Monaco's public API and documented in the README policy.
	 * Returns the entry now representing the path.
	 */
	#swapIfSizeCrossed(path: string, entry: ModelEntry, caretOffset: number): ModelEntry {
		if (!isJsTsPath(path)) return entry;
		const oversized = entry.model.getValueLength() > MAX_TS_FILE_CHARS;
		if (oversized === (entry.kind === 'oversized')) return entry;
		const wasEditorModel = this.#editor?.getModel() === entry.model;
		const position = wasEditorModel ? this.#editor?.getPosition() : null;
		// setModel drops DOM focus in headless and real browsers
		// alike; restore it so typing/undo continues across the swap.
		const hadFocus = wasEditorModel && (this.#editor?.hasTextFocus() ?? false);
		const text = entry.model.getValue();
		entry.binding?.dispose();
		entry.model.dispose();
		if (entry.kind === 'oversized') this.#oversizedModels.delete(path);
		else this.#models.delete(path);
		const next: ModelEntry = oversized
			? {
					model: monaco.editor.createModel(
						text,
						'plaintext',
						monaco.Uri.parse(`${OVERSIZED_URI_PREFIX}${path}`)
					),
					binding: null,
					visited: entry.visited,
					lastUsed: entry.visited ? ++this.#modelSeq : entry.lastUsed,
					kind: 'oversized'
				}
			: {
					model: monaco.editor.createModel(
						text,
						monacoLanguageIdForPath(path),
						monaco.Uri.parse(documentUriForPath(path))
					),
					binding: null,
					visited: entry.visited,
					lastUsed: entry.visited ? ++this.#modelSeq : entry.lastUsed,
					kind: 'worker'
				};
		if (oversized) this.#oversizedModels.set(path, next);
		else this.#models.set(path, next);
		if (wasEditorModel && this.#editor) {
			this.#editor.setModel(next.model);
			if (position) this.#editor.setPosition(position);
			else
				this.#editor.setPosition(next.model.getPositionAt(clampOffset(caretOffset, text.length)));
			if (hadFocus) this.#editor.focus();
		}
		return next;
	}

	async #modelFor(path: string, content: string): Promise<ModelEntry> {
		this.#syncSiblingModels();
		// Re-bound for the activation target: the sync above bounded
		// around the previous active file, so the just-left model
		// still counts as in-snapshot there. Enforcing against the
		// target's own snapshot evicts that stale visited model
		// instead of an in-snapshot sibling.
		const freshBounded = new Set(
			Object.keys(boundSnapshot(this.#callbacks.getWorkspaceFiles?.() ?? {}, path))
		);
		const oversized = isJsTsPath(path) && content.length > MAX_TS_FILE_CHARS;
		if (oversized) {
			const existing = this.#oversizedModels.get(path);
			if (existing) {
				existing.visited = true;
				existing.lastUsed = ++this.#modelSeq;
				return existing;
			}
			const worker = this.#models.get(path);
			if (worker) {
				worker.binding?.dispose();
				worker.model.dispose();
				this.#models.delete(path);
			}
			const entry: ModelEntry = {
				model: monaco.editor.createModel(
					content,
					'plaintext',
					monaco.Uri.parse(`${OVERSIZED_URI_PREFIX}${path}`)
				),
				binding: null,
				visited: true,
				lastUsed: ++this.#modelSeq,
				kind: 'oversized'
			};
			this.#oversizedModels.set(path, entry);
			return entry;
		}
		// Under the limit: an oversized editing model for this path
		// is superseded by a fresh worker model built from `content`.
		const oversizedEntry = this.#oversizedModels.get(path);
		if (oversizedEntry) {
			oversizedEntry.model.dispose();
			this.#oversizedModels.delete(path);
		}
		const cached = this.#models.get(path);
		if (cached) {
			cached.visited = true;
			cached.lastUsed = ++this.#modelSeq;
			this.#enforceModelBudget(freshBounded, path);
			return cached;
		}
		const model = monaco.editor.createModel(
			content,
			monacoLanguageIdForPath(path),
			monaco.Uri.parse(documentUriForPath(path))
		);
		const entry: ModelEntry = {
			model,
			binding: null,
			visited: true,
			lastUsed: ++this.#modelSeq,
			kind: 'worker'
		};
		this.#models.set(path, entry);
		// The just-activated model must never be its own eviction
		// victim even though #path still names the previous file.
		this.#enforceModelBudget(freshBounded, path);
		const format = schemaFormatForPath(path);
		if (format) {
			const providers = await this.#loadProviders();
			if (!this.#destroyed) {
				entry.binding = bindMonacoValidation(monaco, model, providers[format], MARKER_OWNER, 300);
			}
		}
		return entry;
	}

	#applyPendingJump(): void {
		if (!this.#pendingJump || !this.#editor || this.#destroyed) return;
		const { offset, end } = this.#pendingJump;
		this.#pendingJump = null;
		this.jumpTo(offset, end);
	}

	focus(): void {
		if (this.#editor && !this.#destroyed) this.#editor.focus();
	}

	jumpTo(offset: number, end: number = offset): void {
		const editor = this.#editor;
		const model = editor?.getModel();
		if (!editor || !model || this.#destroyed) {
			this.#pendingJump = { offset, end };
			return;
		}
		const length = model.getValueLength();
		const start = model.getPositionAt(clampOffset(offset, length));
		const finish = model.getPositionAt(clampOffset(end, length));
		this.#caretOffset = clampOffset(offset, length);
		editor.setSelection({
			startLineNumber: start.lineNumber,
			startColumn: start.column,
			endLineNumber: finish.lineNumber,
			endColumn: finish.column
		});
		editor.revealPositionInCenter(start);
		editor.focus();
	}

	getCaret(): number {
		const editor = this.#editor;
		const model = editor?.getModel();
		const position = editor?.getPosition();
		if (!editor || !model || !position) return this.#caretOffset;
		return model.getOffsetAt(position);
	}

	getSelection(): { start: number; end: number } {
		const editor = this.#editor;
		const model = editor?.getModel();
		const selection = editor?.getSelection();
		if (!editor || !model || !selection) {
			return { start: this.#caretOffset, end: this.#caretOffset };
		}
		return {
			start: model.getOffsetAt(selection.getStartPosition()),
			end: model.getOffsetAt(selection.getEndPosition())
		};
	}

	/**
	 * Apply an editor palette (or follow the application tokens)
	 * by redefining the Monaco theme. The editor, its model, caret,
	 * selection, focus, and undo history are untouched. Safe to
	 * call before the editor finishes mounting: the new theme is
	 * defined now and the editor is created with it.
	 */
	setPalette(palette: EditorPalette | null): void {
		this.#palette = palette;
		if (!this.#destroyed) {
			applyMonacoTheme(palette);
			this.#editor?.updateOptions({ fontSize: editorFontSize() });
		}
	}

	setDocument(path: string, content: string): Promise<void> {
		const run = async () => {
			await this.ready.catch(() => undefined);
			if (this.#destroyed || !this.#editor) return;
			const entry = await this.#modelFor(path, content);
			if (this.#destroyed || !this.#editor) return;
			this.#suppress = true;
			try {
				if (entry.model.getValue() !== content) {
					entry.model.setValue(content);
				}
				// A programmatic resize can cross the size budget
				// in either direction; swap models if it did.
				const current = this.#swapIfSizeCrossed(path, entry, this.#caretOffset);
				this.#editor.setModel(current.model);
				this.#editor.updateOptions({ ariaLabel: `Editing ${path}`, ...indentOptionsForPath(path) });
			} finally {
				this.#suppress = false;
			}
			this.#path = path;
			this.#applyPendingJump();
		};
		this.#chain = this.#chain.then(run, run);
		return this.#chain;
	}

	resetDocument(path: string, content: string): Promise<void> {
		const run = async () => {
			await this.ready.catch(() => undefined);
			if (this.#destroyed || !this.#editor) return;
			// Fresh model (and fresh undo stack): undo must not
			// resurrect discarded edits after a reset.
			const existing = this.#models.get(path);
			if (existing) {
				existing.binding?.dispose();
				monaco.editor.setModelMarkers(existing.model, MARKER_OWNER, []);
				existing.model.dispose();
				this.#models.delete(path);
			}
			const existingOversized = this.#oversizedModels.get(path);
			if (existingOversized) {
				existingOversized.model.dispose();
				this.#oversizedModels.delete(path);
			}
			const entry = await this.#modelFor(path, content);
			this.#suppress = true;
			try {
				this.#editor.setModel(entry.model);
				this.#editor.updateOptions({ ariaLabel: `Editing ${path}`, ...indentOptionsForPath(path) });
				this.#editor.setPosition(entry.model.getPositionAt(0));
			} finally {
				this.#suppress = false;
			}
			this.#path = path;
			this.#caretOffset = 0;
			this.#applyPendingJump();
		};
		this.#chain = this.#chain.then(run, run);
		return this.#chain;
	}

	async flush(): Promise<void> {
		await this.ready.catch(() => undefined);
		await this.#chain;
	}

	destroy(): void {
		this.#destroyed = true;
		this.#contentListener?.dispose();
		this.#cursorListener?.dispose();
		this.#observer?.disconnect();
		if (this.#mediaQuery && this.#mediaListener) {
			this.#mediaQuery.removeEventListener?.('change', this.#mediaListener);
		}
		this.#editor?.dispose();
		this.#editor = null;
		for (const entry of this.#models.values()) {
			entry.binding?.dispose();
			entry.model.dispose();
		}
		this.#models.clear();
		for (const entry of this.#oversizedModels.values()) {
			entry.model.dispose();
		}
		this.#oversizedModels.clear();
		for (const disposable of providerDisposables) disposable.dispose();
		providerDisposables = [];
		providersRegistered = false;
		this.#host.replaceChildren();
	}
}
