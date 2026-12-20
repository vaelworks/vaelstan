<script lang="ts">
	import { PersonalSettingsController } from '#lib/account/controller.svelte.js';
	import { PersonalBackgroundController } from '#lib/background/controller.svelte.js';
	import type { PersonalBackgroundSuppressedReason } from '#lib/background/personal-background.js';
	import { AppSettingsController } from '#lib/app-settings.svelte.js';
	import {
		effectiveThemeArtId,
		expressiveThemeId,
		shouldLoadThemeArt,
		type ThemeArtEnvironment
	} from '#lib/theme-scenes.js';
	import { ActivityController } from '#lib/activity/controller.svelte.js';
	import { capability, type BackendMode } from '#lib/capability.js';
	import { ChatController } from '#lib/chat/controller.svelte.js';
	import { DiagnosticsController } from '#lib/diagnostics/controller.svelte.js';
	import { LogsController } from '#lib/logs/controller.svelte.js';
	import { MetricsController } from '#lib/metrics/controller.svelte.js';
	import AccountMenu from '#lib/components/account/AccountMenu.svelte';
	import FantasyTrim from '#lib/components/app/FantasyTrim.svelte';
	import GlobalSettingsSheet from '#lib/components/app/GlobalSettingsSheet.svelte';
	import HolidayMotion from '#lib/components/app/HolidayMotion.svelte';
	import HolidayTrim from '#lib/components/app/HolidayTrim.svelte';
	import PersonalBackground from '#lib/components/app/PersonalBackground.svelte';
	import ThemeArt from '#lib/components/app/ThemeArt.svelte';
	import CommandPalette from '#lib/components/app/CommandPalette.svelte';
	import VaelstanMark from '#lib/components/app/VaelstanMark.svelte';
	import ThemePicker from '#lib/components/workspace/ThemePicker.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Tooltip from '#lib/components/ui/tooltip/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import {
		commandPaletteAriaKeyShortcuts,
		commandPaletteShortcutLabel,
		findUniqueSaveTarget,
		isComposingEvent,
		matchesCommandPalette,
		matchesSave,
		routeSaveForActiveElement,
		submitForm
	} from '#lib/keyboard/shortcuts.js';
	import Editor from '#lib/components/workspace/Editor.svelte';
	import Navigator from '#lib/components/workspace/Navigator.svelte';
	import {
		SYSTEM_THEME_IDS,
		THEME_OPTIONS,
		applyThemePreference,
		readThemePreference,
		storeThemePreference,
		THEME_STORAGE_KEY,
		type ThemePreference
	} from '#lib/theme.js';
	import { loadThemeStructure } from '#lib/theme-structure.js';
	import {
		isEditorPalettePreference,
		isHighContrastAppTheme,
		readEditorPalettePreference,
		resolveEffectiveEditorPaletteForTheme,
		storeEditorPalettePreference,
		type EditorPalettePreference
	} from '#lib/editor/theme.js';
	import {
		APP_SHELL_CONTEXT,
		type AppShellContext,
		type DiagnosticsDockTab
	} from '#lib/shell-context.js';
	import { WorkspaceController } from '#lib/workspace/controller.svelte.js';
	import type { SearchHit } from '#lib/workspace/search.js';
	import {
		Activity,
		FileCode,
		LayoutDashboard,
		LayoutGrid,
		Menu,
		MessageSquare,
		Palette,
		PanelLeft,
		PanelLeftClose,
		PanelLeftOpen,
		PanelRight,
		ScrollText,
		Search,
		Settings,
		Shapes,
		ShieldCheck,
		X
	} from '@lucide/svelte';
	import { onMount, setContext, tick } from 'svelte';
	import type { Snippet } from 'svelte';

	interface Props {
		/** Route page content; the workspace editor stays mounted beside it. */
		children?: Snippet;
		/** Current pathname (from the layout's `$app/state` page). */
		pathname?: string;
		/** Build-time backend mode; defaults to the artifact's capability. */
		mode?: BackendMode;
		/** Client-side navigation home, supplied by the layout (`goto`). */
		onGoHome?: () => void | Promise<void>;
		/** App-wide settings controller override (tests). */
		appSettings?: AppSettingsController;
		/** Controller overrides (tests); defaults are created once here. */
		workspace?: WorkspaceController;
		activity?: ActivityController;
		chat?: ChatController;
		logs?: LogsController;
		metrics?: MetricsController;
		diagnostics?: DiagnosticsController;
		account?: PersonalSettingsController;
		/** Personal background controller override (tests). */
		personalBackground?: PersonalBackgroundController;
	}

	let {
		children,
		pathname = typeof window !== 'undefined' ? window.location.pathname : '/',
		mode: modeProp,
		onGoHome,
		workspace: workspaceProp,
		activity: activityProp,
		chat: chatProp,
		logs: logsProp,
		metrics: metricsProp,
		diagnostics: diagnosticsProp,
		account: accountProp,
		appSettings: appSettingsProp,
		personalBackground: personalBackgroundProp
	}: Props = $props();

	// Controllers are created exactly once, here in the shell that
	// outlives route pages; prop overrides are mount-time only.
	// svelte-ignore state_referenced_locally
	const activity = activityProp ?? new ActivityController();
	// svelte-ignore state_referenced_locally
	const workspace = workspaceProp ?? new WorkspaceController({ activity });
	// svelte-ignore state_referenced_locally
	const chat =
		chatProp ??
		new ChatController({
			onTurnFinished: (outcome) => activity.record('chat.turn_finished', outcome)
		});
	// svelte-ignore state_referenced_locally
	const logs = logsProp ?? new LogsController();
	// svelte-ignore state_referenced_locally
	const metrics = metricsProp ?? new MetricsController();
	// svelte-ignore state_referenced_locally
	const diagnostics = diagnosticsProp ?? new DiagnosticsController();
	// svelte-ignore state_referenced_locally
	const account =
		accountProp ??
		new PersonalSettingsController({
			onCommit: (key) => activity.record('settings.changed', key)
		});
	// svelte-ignore state_referenced_locally
	const appSettings = appSettingsProp ?? new AppSettingsController();
	// svelte-ignore state_referenced_locally
	const personalBackground = personalBackgroundProp ?? new PersonalBackgroundController();
	// svelte-ignore state_referenced_locally
	const mode: BackendMode = modeProp ?? capability.mode;

	let themeValue = $state<string>('system');
	/** Editor palette preference (`follow` or a palette id); loaded in onMount. */
	let editorPaletteValue = $state<EditorPalettePreference>('follow');
	/** Live system colour scheme, for resolving the `system` app theme in JS. */
	let systemPrefersDark = $state(false);
	let navigatorSheetOpen = $state(false);
	/** Global settings sheet (cog), owned here so every cog (workspace pane,
	    sheets, Layouts pane) opens the same app-wide surface. Personal
	    settings stay in the account menu. */
	let globalSettingsOpen = $state(false);
	let settingsOpenerId: string | null = null;
	let wasGlobalSettingsOpen = false;

	/** Global diagnostics dock (overlay over any route; last-used tab kept). */
	let diagnosticsDockOpen = $state(false);
	let diagnosticsDockTab = $state<DiagnosticsDockTab>('logs');
	let dockOpenerId = 'diagnostics-dock-trigger';
	let wasDiagnosticsDockOpen = false;

	// The dock (and the log/metrics panels it pulls in) loads lazily on
	// first open, so the shell every route shares stays light.
	type DiagnosticsDockComponent =
		typeof import('#lib/components/diagnostics/DiagnosticsDock.svelte').default;
	let diagnosticsDockComponent = $state<DiagnosticsDockComponent | null>(null);

	function openDiagnosticsDock(tab?: DiagnosticsDockTab): void {
		if (tab !== undefined) diagnosticsDockTab = tab;
		diagnosticsDockOpen = true;
		if (diagnosticsDockComponent === null) {
			void import('#lib/components/diagnostics/DiagnosticsDock.svelte').then((module) => {
				diagnosticsDockComponent = module.default;
			});
		}
	}

	// Closing the dock returns focus to its trigger, like the settings sheet.
	$effect(() => {
		const openNow = diagnosticsDockOpen;
		if (wasDiagnosticsDockOpen && !openNow) {
			const openerId = dockOpenerId;
			void tick().then(() => {
				document.getElementById(openerId)?.focus();
			});
		}
		wasDiagnosticsDockOpen = openNow;
	});

	function openGlobalSettings(openerId: string): void {
		settingsOpenerId = openerId;
		globalSettingsOpen = true;
	}

	// Closing the settings sheet returns focus to the cog that opened it.
	$effect(() => {
		const open = globalSettingsOpen;
		if (wasGlobalSettingsOpen && !open && settingsOpenerId !== null) {
			const openerId = settingsOpenerId;
			settingsOpenerId = null;
			void tick().then(() => {
				document.getElementById(openerId)?.focus();
			});
		}
		wasGlobalSettingsOpen = open;
	});
	/** Account surfaces the command palette opens directly (same dialogs/sheets). */
	let accountProfileOpen = $state(false);
	let accountPersonalSettingsOpen = $state(false);
	let accountDefaultsOpen = $state(false);

	/** Command palette (Ctrl/Cmd+Shift+P or the header button). */
	let commandPaletteOpen = $state(false);
	let commandPaletteOpener: HTMLElement | null = $state(null);
	const paletteShortcutLabel = commandPaletteShortcutLabel();
	const paletteAriaKeyShortcuts = commandPaletteAriaKeyShortcuts();

	/**
	 * Open the palette, remembering the element to refocus on a plain
	 * close. Re-opening while already open keeps the original opener.
	 */
	function openCommandPalette(opener?: HTMLElement | null): void {
		if (commandPaletteOpen) return;
		const active = document.activeElement;
		commandPaletteOpener =
			opener ??
			(active instanceof HTMLElement && active !== document.body ? active : null) ??
			document.getElementById('command-palette-trigger');
		commandPaletteOpen = true;
	}

	let navSheetOpen = $state(false);
	/** Primary rail collapsed to icons; persisted across visits (new key,
	    existing storage keys unchanged). Narrow windows start collapsed. */
	const NAV_COLLAPSED_STORAGE_KEY = 'vaelstan:sample-workspace:nav-collapsed:v1';
	function readNavCollapsed(): boolean {
		try {
			const stored = localStorage.getItem(NAV_COLLAPSED_STORAGE_KEY);
			if (stored !== null) return stored === 'true';
			return typeof window !== 'undefined' && window.innerWidth < 900;
		} catch {
			return false;
		}
	}
	let navCollapsed = $state(typeof localStorage === 'undefined' ? false : readNavCollapsed());
	/** Optional right-hand details inspector (real selection facts only). */
	let inspectorOpen = $state(false);

	/** Flip the primary rail and persist best-effort (never throws). */
	function toggleNav(): void {
		navCollapsed = !navCollapsed;
		try {
			localStorage.setItem(NAV_COLLAPSED_STORAGE_KEY, String(navCollapsed));
		} catch {
			// Storage unavailable: the in-tab choice still applies.
		}
	}
	/** Forced-colors mode suppresses theme art entirely (checked in onMount). */
	let forcedColors = $state(false);
	/** Save-Data / effective-connection / reduced-data facts for the art gate. */
	let themeArtEnv = $state<ThemeArtEnvironment>({});

	const isWorkspace = $derived(pathname === '/');
	const isComponents = $derived(pathname === '/components' || pathname.startsWith('/components/'));
	const isLayouts = $derived(pathname.startsWith('/layouts'));
	const isDashboard = $derived(pathname === '/dashboard');
	const isAdmin = $derived(pathname === '/admin');

	/** Human label for the current location, shown in the top bar. */
	const locationLabel = $derived(
		pathname === '/'
			? 'Editor'
			: pathname === '/logs'
				? 'Logs'
				: pathname === '/diagnostics'
					? 'Diagnostics'
					: pathname === '/chat'
						? 'Chat'
						: isDashboard
							? 'Dashboard'
							: pathname === '/appearance'
								? 'Appearance'
								: pathname === '/sign-in'
									? 'Sign in'
									: isAdmin
										? 'Admin Panel'
										: isComponents
											? 'Components'
											: isLayouts
												? 'Layouts'
												: 'Vaelstan'
	);

	/** Layouts view switcher shown at the top of the centre column. */
	const layoutChoices = [
		{ href: '/layouts/overview', label: 'Overview' },
		{ href: '/layouts/explorer', label: 'Explorer' },
		{ href: '/layouts/workbench', label: 'Workbench' }
	] as const;

	/** Primary rail items (one list; the mobile sheet mirrors these). */
	const navItems = $derived([
		{ href: '/', label: 'Editor', icon: FileCode, active: pathname === '/' },
		{ href: '/logs', label: 'Logs', icon: ScrollText, active: pathname === '/logs' },
		{
			href: '/diagnostics',
			label: 'Diagnostics',
			icon: Activity,
			active: pathname === '/diagnostics'
		},
		{ href: '/chat', label: 'Chat', icon: MessageSquare, active: pathname === '/chat' },
		{
			href: '/dashboard',
			label: 'Dashboard',
			icon: LayoutDashboard,
			active: isDashboard
		},
		{
			href: '/components',
			label: 'Components',
			icon: Shapes,
			active: isComponents
		},
		{
			href: '/layouts/overview',
			label: 'Layouts',
			icon: LayoutGrid,
			active: isLayouts
		},
		{
			href: '/appearance',
			label: 'Appearance',
			icon: Palette,
			active: pathname === '/appearance'
		},
		{
			href: '/admin',
			label: 'Admin',
			icon: ShieldCheck,
			active: isAdmin
		}
	]);

	/**
	 * Read the environment facts that gate theme art. Unknowns (no
	 * connection API, no media query support) count as allowing art.
	 */
	function readThemeArtEnv(): ThemeArtEnvironment {
		const connection = (
			navigator as Navigator & {
				connection?: { saveData?: boolean; effectiveType?: string };
			}
		).connection;
		let reducedData = false;
		try {
			reducedData = window.matchMedia('(prefers-reduced-data: reduce)').matches;
		} catch {
			reducedData = false;
		}
		return {
			saveData: connection?.saveData ?? false,
			effectiveType: connection?.effectiveType,
			reducedData
		};
	}

	// Structure and art derive solely from the one whole-theme
	// preference: an expressive preference frames the shell even when
	// data-saving gates suppress the pictures (structure stays, colours
	// stay); ordinary, high-contrast, and system preferences are plain.
	const expressiveId = $derived(expressiveThemeId(themeValue));
	/**
	 * Expressive structure actually applied: forced colors suppress the
	 * expressive layout entirely (plain shell, stored choice kept) until
	 * forced colors lift, when the selected theme restores as-is.
	 */
	const effectiveStructureId = $derived(forcedColors ? null : expressiveId);
	/**
	 * Themes whose navigator sits on the right visually. The DOM keeps one
	 * stable navigator before the editor in every theme (stable reading and
	 * tab order); only CSS `order` moves it visually, and the mobile
	 * files drawer opens from the right for these themes.
	 */
	// Spring Easter, Storybook, and Pixel Chronicle deliberately use the
	// common shell: left-hand files sheet like every other theme (their
	// landscape art still shows in the rail foot via ThemeArt).
	const rightFiles = $derived(effectiveStructureId === 'st-patricks');
	const artThemeId = $derived(effectiveThemeArtId(themeValue, { ...themeArtEnv, forcedColors }));
	const themeArtEnabled = $derived(
		// The app-wide artwork switch gates every decorative request on
		// top of the data/forced-color gates (which remain stronger).
		appSettings.settings.decorativeArtwork &&
			shouldLoadThemeArt(themeValue, { ...themeArtEnv, forcedColors })
	);

	/**
	 * The editor palette the editor actually renders. Independent
	 * of the app theme; a high-contrast app theme or forced colors
	 * force the application editor colours while keeping the stored
	 * choice, and follow uses the app theme's own follow recipe when
	 * it defines one (see `editor/theme.ts`).
	 */
	const resolvedAppThemeId = $derived(
		themeValue === 'system'
			? systemPrefersDark
				? SYSTEM_THEME_IDS.dark
				: SYSTEM_THEME_IDS.light
			: themeValue
	);
	const effectiveEditorPalette = $derived(
		resolveEffectiveEditorPaletteForTheme(editorPaletteValue, resolvedAppThemeId, forcedColors)
	);
	const editorPaletteForEditor = $derived(effectiveEditorPalette.palette);

	/**
	 * Personal background gates, independent of theme art: ordinary
	 * themes must show a personal background, so `shouldLoadThemeArt`
	 * never applies here. Forced colours and high-contrast themes are
	 * the strongest gates, then the app-wide artwork switch, then the
	 * data-saving facts already tracked for theme art. Suppression
	 * keeps the saved choice intact; it only hides the backdrop.
	 */
	const personalBackgroundSuppressedReason = $derived<PersonalBackgroundSuppressedReason | null>(
		forcedColors
			? 'forced-colors'
			: isHighContrastAppTheme(resolvedAppThemeId)
				? 'high-contrast'
				: !appSettings.settings.decorativeArtwork
					? 'artwork-off'
					: themeArtEnv.saveData
						? 'save-data'
						: themeArtEnv.reducedData
							? 'reduced-data'
							: null
	);
	const personalBackgroundVisible = $derived(
		personalBackgroundSuppressedReason === null && personalBackground.objectUrl !== null
	);

	// Record each view once per pathname (initial load included) with the
	// route enum only — never the URL beyond the known route.
	let lastViewPath: string | null = null;
	$effect(() => {
		const current = pathname;
		if (current === lastViewPath) return;
		lastViewPath = current;
		const outcome =
			current === '/'
				? 'workspace'
				: current === '/logs'
					? 'logs'
					: current === '/diagnostics'
						? 'diagnostics'
						: current === '/chat'
							? 'chat'
							: current === '/appearance'
								? 'appearance'
								: current === '/admin'
									? 'admin'
									: current.startsWith('/components')
										? 'components'
										: current.startsWith('/layouts')
											? 'layouts'
											: undefined;
		if (outcome !== undefined) activity.record('view.opened', outcome);
	});

	onMount(() => {
		activity.load();
		workspace.load();
		const preference = readThemePreference();
		themeValue = preference;
		applyThemePreference(preference, document.documentElement);
		editorPaletteValue = readEditorPalettePreference();
		account.load();
		appSettings.load();
		void personalBackground.load();

		themeArtEnv = readThemeArtEnv();
		const forcedQuery = window.matchMedia('(forced-colors: active)');
		const reducedDataQuery = window.matchMedia('(prefers-reduced-data: reduce)');
		forcedColors = forcedQuery.matches;
		const syncThemeArtEnv = () => {
			forcedColors = forcedQuery.matches;
			themeArtEnv = readThemeArtEnv();
		};
		forcedQuery.addEventListener('change', syncThemeArtEnv);
		reducedDataQuery.addEventListener('change', syncThemeArtEnv);
		const colorSchemeQuery = window.matchMedia('(prefers-color-scheme: dark)');
		systemPrefersDark = colorSchemeQuery.matches;
		const syncColorScheme = () => {
			systemPrefersDark = colorSchemeQuery.matches;
		};
		colorSchemeQuery.addEventListener('change', syncColorScheme);
		// Layer 1 structure loads only for the selected expressive theme.
		const stopStructure = $effect.root(() => {
			$effect(() => {
				void loadThemeStructure(themeValue);
			});
		});
		// Follow connection changes (Save-Data / effective-type) live so
		// the art gate never goes stale while the tab stays open.
		const connection = (
			navigator as Navigator & {
				connection?: {
					addEventListener?: (t: string, fn: () => void) => void;
					removeEventListener?: (t: string, fn: () => void) => void;
				};
			}
		).connection;
		const syncConnection = () => {
			themeArtEnv = readThemeArtEnv();
		};
		connection?.addEventListener?.('change', syncConnection);
		// Another tab's explicit choice wins live: re-resolve through the
		// same generated rules instead of keeping a stale preference.
		const syncStorage = (event: StorageEvent) => {
			if (event.key !== THEME_STORAGE_KEY) return;
			const preference = readThemePreference();
			themeValue = preference;
			applyThemePreference(preference, document.documentElement);
		};
		window.addEventListener('storage', syncStorage);
		// Capture phase: the shell chord routing runs before any editor
		// (CodeMirror, Monaco, textarea) or dialog keydown handler, so
		// Ctrl/Cmd+S and the palette chord behave identically in both
		// rich engines and can never double-save through an editor's
		// own binding. Unrelated keys (Tab, Escape, typing) are untouched.
		window.addEventListener('keydown', handleKeydown, { capture: true });
		return () => {
			window.removeEventListener('keydown', handleKeydown, { capture: true });
			personalBackground.dispose();
			stopStructure();
			connection?.removeEventListener?.('change', syncConnection);
			window.removeEventListener('storage', syncStorage);
			colorSchemeQuery.removeEventListener('change', syncColorScheme);
			forcedQuery.removeEventListener('change', syncThemeArtEnv);
			reducedDataQuery.removeEventListener('change', syncThemeArtEnv);
		};
	});

	async function openFile(path: string): Promise<void> {
		navigatorSheetOpen = false;
		await workspace.openFile(path);
	}

	/**
	 * Open a file chosen from the command palette. Off the workspace
	 * route the shell first navigates home (client-side); the editor
	 * and every file's draft stay mounted in the shell throughout, so
	 * no draft is lost by switching views or files.
	 */
	async function openFileFromPalette(path: string): Promise<void> {
		if (!isWorkspace) await onGoHome?.();
		await workspace.openFile(path);
	}

	async function jumpToHit(hit: SearchHit): Promise<void> {
		navigatorSheetOpen = false;
		await workspace.jumpToHit(hit);
	}

	/**
	 * Choose an editor palette. Only the editor surface restyles
	 * (CSS variables / a Monaco theme redefinition): the app theme
	 * attributes, engine choice, drafts, caret, selection, focus,
	 * and undo are all untouched.
	 */
	function handleEditorPaletteChange(value: string): void {
		if (!isEditorPalettePreference(value)) return;
		const changed = value !== editorPaletteValue;
		editorPaletteValue = value;
		storeEditorPalettePreference(value);
		if (changed) activity.record('appearance.editor_palette_changed', 'ok');
	}

	function handleThemeChange(value: string): void {
		const option = THEME_OPTIONS.find((entry) => entry.value === value);
		if (!option) return;
		const preference = option.value as ThemePreference;
		const changed = preference !== themeValue;
		themeValue = preference;
		// Attribute-only change: focus, selection, scroll, and drafts
		// in the editor are untouched, so nothing flashes or remounts.
		applyThemePreference(preference, document.documentElement);
		const stored = storeThemePreference(preference);
		if (!stored) activity.record('appearance.theme_changed', 'storage_error');
		else if (changed) activity.record('appearance.theme_changed', 'ok');
	}

	/**
	 * Shell keyboard routing, registered in the capture phase (see
	 * `onMount`) so both rich editors and the textarea fallback see
	 * the same chords and neither can swallow or double-handle them.
	 *
	 * - Palette chord opens the command palette from any surface,
	 *   including inside a dialog or editor; Escape then closes only
	 *   the palette layer (dialogs handle their own Escape).
	 * - Save chord routes only to the active surface: an opted-in
	 *   form/scope containing the focus (`requestSubmit`, so existing
	 *   validation and status run), else — on the workspace route
	 *   only — the editor file, else the single unambiguous opted-in
	 *   save on the page. A non-opted form (chat, sign-in), a modal
	 *   with no save for this focus, or the palette itself blocks the
	 *   chord: it is swallowed (no browser Save dialog) but never
	 *   falls through to a background editor or hidden form.
	 * - IME composition events are never routed; key repeats are
	 *   swallowed without acting, so a held chord fires once.
	 */
	function handleKeydown(event: KeyboardEvent): void {
		if (isComposingEvent(event)) return;

		if (matchesCommandPalette(event)) {
			event.preventDefault();
			event.stopPropagation();
			if (!event.repeat) openCommandPalette();
			return;
		}
		if (!matchesSave(event)) return;
		event.preventDefault();
		event.stopPropagation();
		if (event.repeat) return;

		const target =
			event.target instanceof Element
				? event.target
				: document.activeElement instanceof Element
					? document.activeElement
					: null;
		const routing = routeSaveForActiveElement(target);
		if (routing.kind === 'form') {
			submitForm(routing.form);
			return;
		}
		if (routing.kind === 'action') {
			routing.element.click();
			return;
		}
		if (routing.kind === 'blocked') return;

		// Neutral ground: no form or modal contains the focus.
		if (isWorkspace) {
			workspace.saveActive();
			return;
		}
		const unique = findUniqueSaveTarget(document);
		if (unique.kind === 'form') submitForm(unique.form);
		else if (unique.kind === 'action') unique.element.click();
	}

	const shellContext: AppShellContext = {
		workspace,
		account,
		activity,
		chat,
		logs,
		metrics,
		diagnostics,
		mode,
		get themeValue() {
			return themeValue;
		},
		get editorPaletteValue() {
			return editorPaletteValue;
		},
		get editorPaletteEffective() {
			return editorPaletteForEditor;
		},
		get editorPaletteForcedReason() {
			return effectiveEditorPalette.forcedReason;
		},
		get expressiveThemeId() {
			return artThemeId;
		},
		get themeArtEnabled() {
			return themeArtEnabled;
		},
		personalBackground,
		get personalBackgroundVisible() {
			return personalBackgroundVisible;
		},
		get personalBackgroundSuppressedReason() {
			return personalBackgroundSuppressedReason;
		},
		appSettings,
		openGlobalSettings: () => openGlobalSettings('global-settings-cog'),
		openDiagnosticsDock: (tab?: DiagnosticsDockTab) => openDiagnosticsDock(tab),
		onThemeChange: handleThemeChange,
		onEditorPaletteChange: handleEditorPaletteChange,
		goHome: () => onGoHome?.()
	};
	setContext(APP_SHELL_CONTEXT, shellContext);
</script>

<div
	data-vael-part="shell"
	data-vael-artwork={themeArtEnabled ? 'on' : 'off'}
	data-vael-personal-background={personalBackgroundVisible ? 'on' : 'off'}
	class="relative flex h-dvh bg-background text-foreground"
>
	<PersonalBackground
		src={personalBackground.objectUrl}
		opacityPercent={personalBackground.opacityPercent}
		visible={personalBackgroundSuppressedReason === null}
	/>
	<!-- Primary navigation: labelled list on wide screens, icon rail when
	     collapsed or on the mobile sheet below. One list, no header twin. -->
	<aside
		id="primary-navigation"
		data-vael-part="primary-nav"
		aria-label="Primary"
		class={navCollapsed
			? 'hairline-r hidden w-[60px] shrink-0 flex-col bg-[var(--vael-bg-sunken)] motion-safe:transition-[width] md:flex'
			: 'hairline-r hidden w-[192px] shrink-0 flex-col bg-[var(--vael-bg-sunken)] motion-safe:transition-[width] md:flex'}
	>
		<div class="flex h-12 shrink-0 items-center px-2">
			<Button
				variant="ghost"
				size="sm"
				href="/"
				class={navCollapsed
					? 'h-11 min-h-11 w-full justify-center px-0'
					: 'h-11 min-h-11 min-w-0 justify-start px-2'}
				aria-label="Vaelstan — home"
			>
				<span
					data-vael-part="brand-sign"
					class="relative flex items-center gap-2 whitespace-nowrap"
				>
					<VaelstanMark class="size-5 shrink-0" />
					{#if !navCollapsed}
						<span class="relative text-sm font-semibold">
							Vaelstan<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="brand" />
						</span>
					{/if}
				</span>
			</Button>
		</div>

		<nav aria-label="Primary" class="flex flex-col gap-1 px-2 py-2">
			<Tooltip.Provider>
				{#each navItems as item (item.href)}
					{@const Icon = item.icon}
					{@const activeBar = item.active ? 'shadow-[inset_2px_0_0_var(--vael-accent-solid)]' : ''}
					{#if navCollapsed}
						<Tooltip.Root>
							<Tooltip.Trigger>
								{#snippet child({ props })}
									<Button
										{...props}
										variant={item.active ? 'secondary' : 'ghost'}
										size="icon-sm"
										href={item.href}
										aria-label={item.label}
										aria-current={item.active ? 'page' : undefined}
										class={`min-h-11 min-w-11 ${activeBar}`}
									>
										<Icon />
									</Button>
								{/snippet}
							</Tooltip.Trigger>
							<Tooltip.Content side="right">{item.label}</Tooltip.Content>
						</Tooltip.Root>
					{:else}
						<Button
							variant={item.active ? 'secondary' : 'ghost'}
							size="sm"
							href={item.href}
							aria-label={item.label}
							aria-current={item.active ? 'page' : undefined}
							class={`h-11 min-h-11 w-full justify-start gap-2 px-2 ${activeBar}`}
						>
							<Icon />
							<span>{item.label}</span>
						</Button>
					{/if}
				{/each}
			</Tooltip.Provider>
		</nav>

		<div class="hairline-t mt-auto shrink-0 space-y-1 p-2">
			{#if navCollapsed}
				<Tooltip.Provider>
					<Tooltip.Root>
						<Tooltip.Trigger>
							{#snippet child({ props })}
								<Button
									{...props}
									id="global-settings-cog"
									variant="ghost"
									size="icon-sm"
									class="min-h-11 min-w-11"
									aria-label="Global settings"
									onclick={() => openGlobalSettings('global-settings-cog')}
								>
									<Settings />
								</Button>
							{/snippet}
						</Tooltip.Trigger>
						<Tooltip.Content side="right">Global settings</Tooltip.Content>
					</Tooltip.Root>
					<Tooltip.Root>
						<Tooltip.Trigger>
							{#snippet child({ props })}
								<Button
									{...props}
									variant="ghost"
									size="icon-sm"
									class="min-h-11 min-w-11"
									aria-label="Expand navigation"
									aria-expanded={false}
									aria-controls="primary-navigation"
									onclick={toggleNav}
								>
									<PanelLeftOpen />
								</Button>
							{/snippet}
						</Tooltip.Trigger>
						<Tooltip.Content side="right">Expand navigation</Tooltip.Content>
					</Tooltip.Root>
				</Tooltip.Provider>
			{:else}
				<Button
					id="global-settings-cog"
					variant="ghost"
					size="sm"
					class="h-11 min-h-11 w-full justify-start gap-2 px-2"
					aria-label="Global settings"
					onclick={() => openGlobalSettings('global-settings-cog')}
				>
					<Settings />
					<span>Global settings</span>
				</Button>
				<Button
					variant="ghost"
					size="sm"
					class="h-11 min-h-11 w-full justify-start gap-2 px-2"
					aria-label="Collapse navigation"
					aria-expanded={true}
					aria-controls="primary-navigation"
					onclick={toggleNav}
				>
					<PanelLeftClose />
					<span>Collapse navigation</span>
				</Button>
			{/if}
		</div>
	</aside>

	<div data-vael-part="main-column" class="flex min-h-0 min-w-0 flex-1 flex-col">
		<header
			data-vael-part="app-header"
			class="hairline-b relative flex h-12 shrink-0 items-center gap-2 px-3"
		>
			<ThemeArt
				themeId={artThemeId}
				variant="backdrop"
				artEnabled={themeArtEnabled}
				class="absolute inset-0"
			/>
			<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="nav" />
			<HolidayMotion themeId={artThemeId} artEnabled={themeArtEnabled} />
			<div data-vael-part="masthead" class="contents">
				<Button
					variant="ghost"
					size="icon-sm"
					class="min-h-11 min-w-11 md:hidden"
					aria-label="Open navigation menu"
					onclick={() => (navSheetOpen = true)}
				>
					<Menu />
				</Button>
				{#if isWorkspace}
					<Button
						variant="ghost"
						size="icon-sm"
						class="min-h-11 min-w-11 md:hidden"
						id="workspace-navigator-button"
						aria-label="Open workspace navigator"
						onclick={() => (navigatorSheetOpen = true)}
					>
						<PanelLeft />
					</Button>
				{/if}

				<div class="flex min-w-0 items-center gap-2" data-vael-part="location">
					<span class="shrink-0 text-sm font-medium">{locationLabel}</span>
					{#if isWorkspace}
						<span
							data-vael-part="location-path"
							class="hidden min-w-0 truncate text-sm text-muted-foreground sm:block"
							title={workspace.activePath}
						>
							{workspace.activePath}
						</span>
					{/if}
				</div>

				{#if isLayouts}
					<nav
						aria-label="Layouts views"
						data-vael-part="layouts-switcher"
						class="hidden items-center gap-1 md:flex"
					>
						{#each layoutChoices as choice (choice.href)}
							<Button
								variant={pathname === choice.href ? 'secondary' : 'ghost'}
								size="sm"
								href={choice.href}
								class="h-11 min-h-11 px-2 lg:px-3"
								aria-current={pathname === choice.href ? 'page' : undefined}
							>
								{choice.label}
							</Button>
						{/each}
					</nav>
				{/if}

				<!-- Command trigger slot: compact visible command-palette trigger
				     (Ctrl+Shift+P) in the reserved slot; the bounded theme companion
				     illustration stays beside it on wide screens (h-12, no layout gap). -->
				<div
					data-vael-part="command-trigger-slot"
					class="flex min-w-0 items-center justify-end gap-2 xl:flex-1"
				>
					<Tooltip.Provider delayDuration={600}>
						<Tooltip.Root>
							<Tooltip.Trigger>
								{#snippet child({ props })}
									<Button
										{...props}
										id="command-palette-trigger"
										variant="ghost"
										size="sm"
										class="h-11 min-h-11 gap-2 px-2"
										aria-label="Open command palette"
										aria-keyshortcuts={paletteAriaKeyShortcuts}
										aria-haspopup="dialog"
										onclick={(event) => openCommandPalette(event.currentTarget)}
									>
										<Search />
										<span class="hidden lg:inline">Commands</span>
										<kbd
											aria-hidden="true"
											class="hidden rounded-none border border-border bg-muted px-1 font-mono text-[0.65rem] text-muted-foreground xl:inline"
										>
											{paletteShortcutLabel}
										</kbd>
									</Button>
								{/snippet}
							</Tooltip.Trigger>
							<Tooltip.Content>
								<p>
									Command palette · <span class="font-mono">{paletteShortcutLabel}</span>
								</p>
							</Tooltip.Content>
						</Tooltip.Root>
					</Tooltip.Provider>
					<ThemeArt
						themeId={artThemeId}
						variant="companion"
						artEnabled={themeArtEnabled}
						part="theme-companion"
						class="pointer-events-none hidden h-12 w-16 shrink-0 xl:block"
					/>
				</div>

				<div class="ml-auto flex items-center gap-2">
					<Button
						id="diagnostics-dock-trigger"
						variant="ghost"
						size="icon-sm"
						class="min-h-11 min-w-11"
						aria-label="Open diagnostics dock"
						title="Diagnostics dock"
						onclick={() => {
							dockOpenerId = 'diagnostics-dock-trigger';
							openDiagnosticsDock();
						}}
					>
						<Activity />
					</Button>
					<Button
						id="details-inspector-toggle"
						variant="ghost"
						size="icon-sm"
						class="hidden min-h-11 min-w-11 min-[1280px]:inline-flex"
						aria-label="Toggle details panel"
						aria-pressed={inspectorOpen}
						aria-controls="details-inspector"
						onclick={() => (inspectorOpen = !inspectorOpen)}
					>
						<PanelRight />
					</Button>
					<ThemePicker value={themeValue} onChange={handleThemeChange} />
					<AccountMenu
						controller={account}
						{themeValue}
						onThemeChange={handleThemeChange}
						{editorPaletteValue}
						onEditorPaletteChange={handleEditorPaletteChange}
						editorPaletteEffective={editorPaletteForEditor}
						editorPaletteForcedReason={effectiveEditorPalette.forcedReason}
						bind:profileOpen={accountProfileOpen}
						bind:personalSettingsOpen={accountPersonalSettingsOpen}
						bind:defaultsOpen={accountDefaultsOpen}
					/>
				</div>
			</div>
		</header>

		<GlobalSettingsSheet bind:open={globalSettingsOpen} controller={appSettings} />

		<CommandPalette
			bind:open={commandPaletteOpen}
			{workspace}
			opener={commandPaletteOpener}
			onOpenFile={openFileFromPalette}
			onSaveActiveFile={() => workspace.saveActive()}
			onOpenDiagnostics={(tab) => openDiagnosticsDock(tab)}
			onOpenGlobalSettings={() => openGlobalSettings('command-palette-trigger')}
			onOpenProfile={() => (accountProfileOpen = true)}
			onOpenPersonalSettings={() => (accountPersonalSettingsOpen = true)}
			onOpenApplicationDefaults={() => (accountDefaultsOpen = true)}
			{themeValue}
			onThemeChange={handleThemeChange}
		/>

		{#if diagnosticsDockComponent !== null}
			{@const DiagnosticsDock = diagnosticsDockComponent}
			<DiagnosticsDock
				bind:open={diagnosticsDockOpen}
				bind:tab={diagnosticsDockTab}
				{mode}
				{logs}
				{metrics}
				{diagnostics}
				{activity}
			/>
		{/if}

		<Sheet.Root bind:open={navSheetOpen}>
			<Sheet.Content side="left" class="w-[85vw] max-w-[320px] gap-0 p-0">
				<Sheet.Header class="hairline-b px-4 py-3">
					<Sheet.Title>Navigation</Sheet.Title>
					<Sheet.Description class="sr-only">Views of this app</Sheet.Description>
				</Sheet.Header>
				<nav aria-label="Primary" class="flex flex-col gap-1 px-3 py-3">
					<Button
						variant={pathname === '/' ? 'secondary' : 'ghost'}
						size="sm"
						href="/"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={pathname === '/' ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<FileCode />
						Editor
					</Button>
					<Button
						variant={pathname === '/logs' ? 'secondary' : 'ghost'}
						size="sm"
						href="/logs"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={pathname === '/logs' ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<ScrollText />
						Logs
					</Button>
					<Button
						variant={pathname === '/diagnostics' ? 'secondary' : 'ghost'}
						size="sm"
						href="/diagnostics"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={pathname === '/diagnostics' ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<Activity />
						Diagnostics
					</Button>
					<Button
						variant={pathname === '/chat' ? 'secondary' : 'ghost'}
						size="sm"
						href="/chat"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={pathname === '/chat' ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<MessageSquare />
						Chat
					</Button>
					<Button
						variant={isDashboard ? 'secondary' : 'ghost'}
						size="sm"
						href="/dashboard"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={isDashboard ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<LayoutDashboard />
						Dashboard
					</Button>
					<Button
						variant={isComponents ? 'secondary' : 'ghost'}
						size="sm"
						href="/components"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={isComponents ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<Shapes />
						Components
					</Button>
					<Button
						variant={isLayouts ? 'secondary' : 'ghost'}
						size="sm"
						href="/layouts/overview"
						class="h-11 min-h-11 justify-start px-3"
						aria-label="Layouts"
						aria-current={isLayouts ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<LayoutGrid />
						Layouts
					</Button>
					<Button
						variant={pathname === '/appearance' ? 'secondary' : 'ghost'}
						size="sm"
						href="/appearance"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={pathname === '/appearance' ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<Palette />
						Appearance
					</Button>
					<Button
						variant={isAdmin ? 'secondary' : 'ghost'}
						size="sm"
						href="/admin"
						class="h-11 min-h-11 justify-start px-3"
						aria-current={isAdmin ? 'page' : undefined}
						onclick={() => (navSheetOpen = false)}
					>
						<ShieldCheck />
						Admin
					</Button>
					<p class="px-3 pt-2 text-xs text-muted-foreground">
						{mode === 'server'
							? 'Local server mode · chat and logs stay on this machine'
							: 'Static preview · no server, nothing leaves this browser'}
					</p>
				</nav>
			</Sheet.Content>
		</Sheet.Root>

		<div data-vael-part="content" class="relative flex min-h-0 flex-1">
			<ThemeArt
				themeId={artThemeId}
				variant="backdrop"
				artEnabled={themeArtEnabled}
				part="content-backdrop"
				class="content-backdrop"
			/>
			<div
				data-vael-part="workspace"
				class={isWorkspace ? 'flex min-h-0 min-w-0 flex-1' : 'hidden'}
				inert={!isWorkspace}
				aria-hidden={!isWorkspace}
			>
				{#snippet navigatorPanel()}
					<aside
						data-vael-part="navigator-panel"
						class="hairline-r hidden w-[260px] shrink-0 flex-col bg-[var(--vael-bg-sunken)] md:flex"
					>
						<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="panel-top" />
						<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="panel-spot" />
						<FantasyTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="panel-spot" />
						<Navigator
							idPrefix="aside"
							files={workspace.fileEntries}
							activePath={workspace.activePath}
							bind:query={workspace.query}
							hits={workspace.hits}
							onOpenFile={openFile}
							onJump={jumpToHit}
						/>
						<ThemeArt
							themeId={artThemeId}
							variant="rail"
							artEnabled={themeArtEnabled}
							class="h-[min(270px,26dvh)] w-full shrink-0"
						/>
						<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="pocket" />
						<FantasyTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="pocket" />
					</aside>
				{/snippet}
				{@render navigatorPanel()}

				<Sheet.Root bind:open={navigatorSheetOpen}>
					<Sheet.Content
						side={rightFiles ? 'right' : 'left'}
						class="w-[85vw] max-w-[320px] gap-0 p-0"
					>
						<Sheet.Header class="hairline-b relative px-4 py-3">
							<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="sheet-spot" />
							<Sheet.Title>Workspace navigator</Sheet.Title>
							<Sheet.Description class="sr-only">Files and search</Sheet.Description>
						</Sheet.Header>
						<div class="flex min-h-0 flex-1 flex-col">
							<Navigator
								idPrefix="sheet"
								files={workspace.fileEntries}
								activePath={workspace.activePath}
								bind:query={workspace.query}
								hits={workspace.hits}
								onOpenFile={openFile}
								onJump={jumpToHit}
							/>
							<ThemeArt
								themeId={artThemeId}
								variant="rail"
								artEnabled={themeArtEnabled}
								class="h-[min(270px,26dvh)] w-full shrink-0"
							/>
							<FantasyTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="sheet-spot" />
							<div class="hairline-t shrink-0 p-2">
								<Button
									id="global-settings-cog-sheet"
									variant="ghost"
									size="sm"
									class="h-11 min-h-11 w-full justify-start gap-2 px-2"
									aria-label="Global settings"
									onclick={() => {
										navigatorSheetOpen = false;
										void tick().then(() => openGlobalSettings('workspace-navigator-button'));
									}}
								>
									<Settings />
									Global settings
								</Button>
							</div>
						</div>
					</Sheet.Content>
				</Sheet.Root>

				<main
					aria-label="Editor"
					data-vael-part="work-panel"
					class="flex min-w-0 flex-1 flex-col bg-[var(--vael-bg-surface)]"
				>
					{#if workspace.storageError !== null}
						<div
							role="alert"
							data-vael-part="status-alert"
							class="hairline-b shrink-0 bg-[var(--vael-status-danger-tint)] px-3 py-2 text-sm text-[var(--vael-status-danger)]"
						>
							{workspace.storageError}
						</div>
					{/if}
					<Editor
						path={workspace.activePath}
						content={workspace.activeContent}
						dirty={workspace.dirtyPaths.has(workspace.activePath)}
						caretLine={workspace.caret.line}
						resetToken={workspace.resetToken}
						editorPalette={editorPaletteForEditor}
						bind:handle={workspace.editorHandle}
						workspaceFiles={() => workspace.drafts}
						onContent={(content, offset) => workspace.handleContent(content, offset)}
						onCaret={(offset) => workspace.handleCaret(offset)}
						onSave={() => workspace.saveActive()}
						onReset={() => void workspace.resetActive()}
						onEngineChange={(kind) => activity.record('editor.engine_changed', kind)}
					/>
				</main>
			</div>

			<div
				class={isWorkspace ? 'hidden' : 'flex min-h-0 min-w-0 flex-1 flex-col'}
				inert={isWorkspace}
				aria-hidden={isWorkspace}
			>
				<div
					data-vael-part="view-panel"
					class="flex min-h-0 flex-1 flex-col bg-[var(--vael-bg-canvas)]"
				>
					{#if pathname !== '/chat' && pathname !== '/appearance'}
						<HolidayTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="card-spot" />
						<FantasyTrim themeId={artThemeId} artEnabled={themeArtEnabled} spot="card-spot" />
					{/if}
					{@render children?.()}
				</div>
			</div>

			<aside
				id="details-inspector"
				data-vael-part="details-inspector"
				aria-label="Details"
				hidden={!inspectorOpen}
				class={inspectorOpen
					? 'hairline-l hidden w-[260px] shrink-0 flex-col bg-[var(--vael-bg-sunken)] min-[1280px]:flex'
					: 'hidden w-[260px] shrink-0 flex-col'}
			>
				{#if inspectorOpen}
					<div class="hairline-b flex h-11 shrink-0 items-center gap-2 px-3">
						<h2 class="text-sm font-semibold">Details</h2>
						<Button
							variant="ghost"
							size="icon-sm"
							class="ml-auto min-h-11 min-w-11"
							aria-label="Close details panel"
							onclick={() => (inspectorOpen = false)}
						>
							<X />
						</Button>
					</div>
					<dl class="min-h-0 space-y-3 overflow-y-auto px-3 py-3 text-sm">
						<div>
							<dt class="text-xs text-muted-foreground">View</dt>
							<dd class="truncate font-medium">{locationLabel}</dd>
						</div>
						<div>
							<dt class="text-xs text-muted-foreground">Path</dt>
							<dd class="truncate font-medium" title={pathname}>{pathname}</dd>
						</div>
						<div>
							<dt class="text-xs text-muted-foreground">Mode</dt>
							<dd class="font-medium">
								{mode === 'server' ? 'Local server mode' : 'Static preview'}
							</dd>
						</div>
						{#if isWorkspace}
							<div>
								<dt class="text-xs text-muted-foreground">File</dt>
								<dd class="truncate font-medium" title={workspace.activePath}>
									{workspace.activePath}
								</dd>
							</div>
							<div>
								<dt class="text-xs text-muted-foreground">Status</dt>
								<dd class="font-medium">
									{workspace.dirtyPaths.has(workspace.activePath) ? 'Unsaved changes' : 'Saved'}
								</dd>
							</div>
							<div>
								<dt class="text-xs text-muted-foreground">Caret</dt>
								<dd class="font-medium">
									Ln {workspace.caret.line}, Col {workspace.caret.column}
								</dd>
							</div>
							<div>
								<dt class="text-xs text-muted-foreground">Lines</dt>
								<dd class="font-medium tabular-nums">
									{workspace.activeContent.split('\n').length}
								</dd>
							</div>
							<div>
								<dt class="text-xs text-muted-foreground">Characters</dt>
								<dd class="font-medium tabular-nums">{workspace.activeContent.length}</dd>
							</div>
						{:else if isLayouts}
							<div>
								<dt class="text-xs text-muted-foreground">Layout</dt>
								<dd class="font-medium">
									{layoutChoices.find((choice) => choice.href === pathname)?.label ?? 'Overview'}
								</dd>
							</div>
						{/if}
					</dl>
				{/if}
			</aside>
		</div>

		<footer
			data-vael-part="status"
			class={appSettings.settings.showStatusBar
				? 'hairline-t relative flex h-7 shrink-0 items-center gap-4 px-3 font-mono text-xs text-muted-foreground'
				: 'sr-only'}
		>
			{#if isWorkspace}
				<span>Ln {workspace.caret.line}, Col {workspace.caret.column}</span>
			{/if}
			<span
				data-vael-part="backend-mode"
				class="ml-auto whitespace-nowrap"
				title={mode === 'server'
					? 'Local server mode · chat and logs stay on this machine'
					: 'Static preview · no server, nothing leaves this browser'}
			>
				{mode === 'server' ? 'Local server mode' : 'Static preview'}
			</span>
			{#if isWorkspace}
				<span aria-live="polite" class="whitespace-nowrap">
					{workspace.dirtyPaths.size === 0
						? 'All files saved'
						: `${workspace.dirtyPaths.size} ${
								workspace.dirtyPaths.size === 1 ? 'file' : 'files'
							} unsaved`}
				</span>
			{/if}
		</footer>
	</div>
</div>
