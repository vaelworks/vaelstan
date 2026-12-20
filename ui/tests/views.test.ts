import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resolveBackendMode } from '#lib/capability.js';
import { ActivityController } from '#lib/activity/controller.svelte.js';
import { ACTIVITY_STORAGE_KEY } from '#lib/activity/storage.js';
import { PersonalSettingsController } from '#lib/account/controller.svelte.js';
import LocalLogView from '#lib/components/logs/LocalLogView.svelte';
import { ChatController } from '#lib/chat/controller.svelte.js';
import { LogsController } from '#lib/logs/controller.svelte.js';
import { MetricsController } from '#lib/metrics/controller.svelte.js';
import AppearanceRoute from '#lib/components/appearance/AppearanceRoute.svelte';
import ChatRoute from '#lib/components/chat/ChatRoute.svelte';
import DiagnosticsRoute from '#lib/components/diagnostics/DiagnosticsRoute.svelte';
import LogsRoute from '#lib/components/logs/LogsRoute.svelte';
import Harness from './views-harness.svelte';

const ACTIVITY_KEY = ACTIVITY_STORAGE_KEY;

function editor(): HTMLTextAreaElement {
	return screen.getByLabelText(/Editing /) as HTMLTextAreaElement;
}

describe('backend capability (pure-function contract)', () => {
	it('maps build-time values fail-closed', () => {
		expect(resolveBackendMode('static')).toBe('static');
		expect(resolveBackendMode('server')).toBe('server');
		expect(resolveBackendMode(undefined)).toBe('server');
		expect(resolveBackendMode('bogus')).toBe('static');
		expect(resolveBackendMode('')).toBe('static');
	});
});

describe('local activity log', () => {
	beforeEach(() => {
		localStorage.clear();
	});
	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('records, persists, and reloads bounded entries', () => {
		let now = 1_700_000_000_000;
		const activity = new ActivityController({ nowFn: () => (now += 1000) });
		activity.record('workspace.saved', 'ok');
		activity.record('appearance.theme_changed', 'ok');
		activity.record('view.opened', 'logs');

		const stored = JSON.parse(localStorage.getItem(ACTIVITY_KEY) ?? '[]') as unknown[];
		expect(stored).toHaveLength(3);

		const reloaded = new ActivityController();
		reloaded.load();
		expect(reloaded.entries.map((entry) => entry.kind)).toEqual([
			'workspace.saved',
			'appearance.theme_changed',
			'view.opened'
		]);
		expect(reloaded.countByKind('workspace.saved')).toBe(1);
		expect(reloaded.countByLevel('debug')).toBe(1);
		expect(reloaded.storageError).toBeNull();
	});

	it('drops unknown kinds/outcomes on load (persisted data is a trust boundary)', () => {
		localStorage.setItem(
			ACTIVITY_KEY,
			JSON.stringify([
				{ seq: 1, tsMs: 1000, kind: 'workspace.saved', outcome: 'ok' },
				// A path-like/free-text kind and a prompt-like outcome must
				// never survive reload.
				{ seq: 2, tsMs: 2000, kind: 'workspace.saved:README.md', outcome: 'ok' },
				{ seq: 3, tsMs: 3000, kind: 'chat.turn_finished', outcome: 'show me the prompt' },
				{ seq: 4, tsMs: 4000, kind: 'view.opened', outcome: 'logs' },
				// The closed components outcome (component-page navigation)
				// is part of the vocabulary and survives reload.
				{ seq: 5, tsMs: 5000, kind: 'view.opened', outcome: 'components' },
				'not an entry'
			])
		);
		const activity = new ActivityController();
		activity.load();
		expect(activity.entries.map((entry) => entry.seq)).toEqual([1, 4, 5]);
		expect(JSON.stringify(activity.entries)).not.toContain('README');
		expect(JSON.stringify(activity.entries)).not.toContain('prompt');
	});

	it('surfaces corrupt storage instead of throwing', () => {
		localStorage.setItem(ACTIVITY_KEY, '{not json');
		const activity = new ActivityController();
		activity.load();
		expect(activity.storageError).toContain('could not');
		expect(activity.entries.map((entry) => entry.kind)).toEqual(['storage.read_failed']);
	});

	it('caps the log at 512 entries', () => {
		// Seed 511 valid persisted entries through real storage and load the
		// real controller, then record across the boundary. This exercises
		// the exact 512 cap, eviction, order, and persisted reload without
		// 600 full-log rewrites (each record re-serializes the whole log).
		const seqRange = (first: number, count: number) =>
			Array.from({ length: count }, (_, index) => first + index);
		const seeded = seqRange(1, 511).map((seq) => ({
			seq,
			tsMs: 1_700_000_000_000 + seq * 1000,
			kind: 'workspace.file_opened'
		}));
		localStorage.setItem(ACTIVITY_KEY, JSON.stringify(seeded));

		const activity = new ActivityController();
		activity.load();
		expect(activity.storageError).toBeNull();
		expect(activity.entries.map((entry) => entry.seq)).toEqual(seqRange(1, 511));

		// Reaching exactly 512 retained entries evicts nothing yet.
		activity.record('workspace.file_opened');
		expect(activity.entries.map((entry) => entry.seq)).toEqual(seqRange(1, 512));

		// The 513th entry evicts the oldest (seq 1) and is retained newest,
		// with the surviving entries in their original order at the cap.
		activity.record('workspace.file_opened');
		const expected = seqRange(2, 512);
		expect(activity.entries).toHaveLength(512);
		expect(activity.entries.map((entry) => entry.seq)).toEqual(expected);
		expect(activity.storageError).toBeNull();

		// The capped sequence is what was persisted, and a fresh controller
		// reloads exactly it.
		const stored = JSON.parse(localStorage.getItem(ACTIVITY_KEY) ?? '[]') as Array<{
			seq: number;
		}>;
		expect(stored.map((entry) => entry.seq)).toEqual(expected);
		const reloaded = new ActivityController();
		reloaded.load();
		expect(reloaded.storageError).toBeNull();
		expect(reloaded.entries).toHaveLength(512);
		expect(reloaded.entries.map((entry) => entry.seq)).toEqual(expected);
	});

	it('clear removes the stored log', () => {
		const activity = new ActivityController();
		activity.record('workspace.saved', 'ok');
		expect(localStorage.getItem(ACTIVITY_KEY)).not.toBeNull();
		activity.clear();
		expect(activity.entries).toEqual([]);
		expect(localStorage.getItem(ACTIVITY_KEY)).toBeNull();
	});
});

describe('static-mode views', () => {
	beforeEach(() => {
		localStorage.setItem('vaelstan:sample-workspace:editor-engine:v1', 'textarea');
	});
	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('records real actions across navigation with zero fetch calls', async () => {
		const fetchFn = vi.fn(async () => {
			throw new Error('static mode must not fetch');
		});
		vi.stubGlobal('fetch', fetchFn);

		const { container, rerender } = render(Harness, {
			props: { pathname: '/', mode: 'static' as const }
		});
		await fireEvent.input(editor(), { target: { value: 'secret draft words\n' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		await rerender({ pathname: '/appearance', mode: 'static' });
		// Scope to the view's own picker: the header carries the same
		// trigger, and both drive the one shell-owned preference.
		const panel = container.querySelector('[data-vael-part="view-panel"]') as HTMLElement;
		await fireEvent.click(within(panel).getByRole('button', { name: /Appearance:/ }));
		await fireEvent.input(screen.getByLabelText('Search themes'), {
			target: { value: 'cobalt' }
		});
		await fireEvent.click(await screen.findByText('Midnight Cobalt'));
		await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));
		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('midnight-cobalt');

		await rerender({ pathname: '/logs', mode: 'static' });
		expect(await screen.findByText('Browser-local activity')).toBeTruthy();
		expect(screen.getByText('File saved')).toBeTruthy();
		expect(screen.getByText('Theme changed')).toBeTruthy();
		expect(screen.getAllByText('View opened').length).toBeGreaterThan(0);
		// No draft text, file name, or search text in the local log view.
		const logRegion = container.querySelector('[data-vael-part="logs"]');
		expect(logRegion?.textContent).not.toContain('secret draft words');
		expect(logRegion?.textContent).not.toContain('README.md');
		expect(fetchFn, 'static mode makes no /api requests').not.toHaveBeenCalled();

		await rerender({ pathname: '/diagnostics', mode: 'static' });
		expect(await screen.findByText('Local diagnostics')).toBeTruthy();
		const diagnosticsRegion = container.querySelector('[data-vael-part="diagnostics"]');
		expect(diagnosticsRegion?.textContent).toContain('File saved');
		expect(fetchFn).not.toHaveBeenCalled();

		await rerender({ pathname: '/chat', mode: 'static' });
		expect(await screen.findByText('Local demo · no model connected')).toBeTruthy();
		expect(screen.getByLabelText('Chat message')).toBeTruthy();
		expect(fetchFn).not.toHaveBeenCalled();

		await rerender({ pathname: '/', mode: 'static' });
		expect(editor().value).toBe('secret draft words\n');
	}, 20000);

	it('local log view filters, pauses, follows, copies, and clears', async () => {
		const activity = new ActivityController();
		activity.record('workspace.saved', 'ok');
		activity.record('workspace.save_failed', 'storage_error');
		activity.record('view.opened', 'workspace');
		render(LocalLogView, { props: { controller: activity } });

		expect(screen.getByText('File saved')).toBeTruthy();
		expect(screen.getByText('Storage error')).toBeTruthy();

		await fireEvent.input(screen.getByLabelText('Filter activity'), {
			target: { value: 'save failed' }
		});
		expect(screen.queryByText('File saved')).toBeNull();
		expect(screen.getByText('File save failed')).toBeTruthy();
		await fireEvent.input(screen.getByLabelText('Filter activity'), { target: { value: '' } });
		expect(screen.getByText('File saved')).toBeTruthy();

		const follow = screen.getByRole('button', { name: /Follow/ });
		expect(follow.getAttribute('aria-pressed')).toBe('true');
		await fireEvent.click(follow);
		expect(follow.getAttribute('aria-pressed')).toBe('false');

		await fireEvent.click(screen.getByRole('button', { name: /Pause/ }));
		activity.record('appearance.theme_changed', 'ok');
		expect(await screen.findByText(/new hidden/)).toBeTruthy();
		expect(screen.queryByText('Theme changed')).toBeNull();
		await fireEvent.click(screen.getByRole('button', { name: /Resume/ }));
		expect(screen.getByText('Theme changed')).toBeTruthy();

		const writeText = vi.fn(async (_text: string) => undefined);
		Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
		await fireEvent.click(screen.getByRole('button', { name: /Copy/ }));
		expect(writeText).toHaveBeenCalledTimes(1);
		const copied = String(writeText.mock.calls[0][0]);
		expect(copied).toContain('INFO File saved OK');
		expect(copied).toContain('ERROR File save failed Storage error');
		expect(copied).not.toContain('README');

		await fireEvent.click(screen.getByRole('button', { name: /Clear activity/ }));
		const dialog = await screen.findByRole('alertdialog');
		await fireEvent.click(within(dialog).getByRole('button', { name: 'Clear activity' }));
		expect(screen.getByText(/No activity recorded yet/)).toBeTruthy();
		expect(activity.entries).toEqual([]);
		expect(localStorage.getItem(ACTIVITY_KEY)).toBeNull();
	});

	it('static chat route runs the labelled local demo and makes no requests', async () => {
		const fetchFn = vi.fn(async () => {
			throw new Error('must not fetch');
		});
		const chat = new ChatController({
			fetchFn: fetchFn as unknown as typeof fetch,
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		render(ChatRoute, { props: { chat, mode: 'static' as const } });
		expect(screen.getByText('Local demo · no model connected')).toBeTruthy();
		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		expect(composer).toBeTruthy();
		await fireEvent.input(composer, {
			target: { value: 'How does literal search work in this notebook?' }
		});
		await fireEvent.keyDown(composer, { key: 'Enter' });
		expect(await screen.findByText(/Search is literal/, undefined, { timeout: 5000 })).toBeTruthy();
		expect(fetchFn).not.toHaveBeenCalled();
		// Nothing was saved: the before-saving choice has not been made.
		expect(localStorage.getItem('vaelstan:sample-workspace:chat-history:local:v1')).toBeNull();
	});

	it('static diagnostics derive honest local counts only', () => {
		const activity = new ActivityController();
		activity.record('workspace.saved', 'ok');
		activity.record('workspace.saved', 'ok');
		activity.record('workspace.save_failed', 'storage_error');
		render(DiagnosticsRoute, {
			props: {
				activity,
				mode: 'static' as const,
				unsavedCount: 2,
				workspaceStorageProblem: true
			}
		});
		expect(screen.getByText('Local diagnostics')).toBeTruthy();
		const savedRow = screen.getByText('File saved').closest('tr');
		expect(savedRow?.textContent).toContain('2');
		const failedRow = screen.getByText('File save failed').closest('tr');
		expect(failedRow?.textContent).toContain('1');
		expect(screen.queryByRole('tab')).toBeNull();
		const storageText = screen.getByText('Saved files').closest('tr')?.textContent;
		expect(storageText).toContain('Problem reported');
		expect(screen.getByText(/2 files have unsaved changes/)).toBeTruthy();
	});

	it('appearance view drives the one whole-theme picker with no independent skin control', async () => {
		const account = new PersonalSettingsController();
		account.load();
		const onThemeChange = vi.fn();
		render(AppearanceRoute, { props: { account, onThemeChange } });
		expect(screen.getByRole('heading', { name: 'Appearance', level: 1 })).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Theme', level: 2 })).toBeTruthy();
		// The retired independent skin chooser is gone from this surface.
		expect(screen.queryByText('Visual style')).toBeNull();
		expect(screen.queryByRole('radio', { name: /Winter Yuletide/ })).toBeNull();
		expect(screen.queryByRole('radio', { name: /Halloween/ })).toBeNull();

		await fireEvent.click(screen.getByRole('button', { name: /Appearance:/ }));
		await fireEvent.input(screen.getByLabelText('Search themes'), {
			target: { value: 'cobalt' }
		});
		await fireEvent.click(await screen.findByText('Midnight Cobalt'));
		// Staged only: nothing commits until Apply theme.
		expect(onThemeChange).not.toHaveBeenCalled();
		await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));
		expect(onThemeChange).toHaveBeenCalledWith('midnight-cobalt');
	});

	it('mobile navigation sheet lists every view link', async () => {
		render(Harness, { props: { pathname: '/', mode: 'static' as const } });
		await fireEvent.click(screen.getByRole('button', { name: 'Open navigation menu' }));
		const sheet = document.querySelector('[data-slot="sheet-content"]');
		expect(sheet).toBeTruthy();
		const hrefs = [...(sheet as HTMLElement).querySelectorAll('a')].map((link) =>
			link.getAttribute('href')
		);
		expect(hrefs).toEqual([
			'/',
			'/logs',
			'/diagnostics',
			'/chat',
			'/dashboard',
			'/components',
			'/layouts/overview',
			'/appearance',
			'/admin'
		]);
	});

	it('static route views have no axe violations', async () => {
		const activity = new ActivityController();
		activity.record('workspace.saved', 'ok');
		const logsView = render(LogsRoute, { props: { activity, mode: 'static' as const } });
		expect((await axe(logsView.container)).violations).toEqual([]);
		logsView.unmount();

		const chatView = render(ChatRoute, { props: { mode: 'static' as const } });
		expect((await axe(chatView.container)).violations).toEqual([]);
		chatView.unmount();

		const diagnosticsView = render(DiagnosticsRoute, {
			props: { activity, mode: 'static' as const }
		});
		expect((await axe(diagnosticsView.container)).violations).toEqual([]);
		diagnosticsView.unmount();

		const appearanceView = render(AppearanceRoute);
		expect((await axe(appearanceView.container)).violations).toEqual([]);
	});
});

describe('server-mode routes', () => {
	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('logs route ends terminally on a missing backend instead of retrying', async () => {
		const fetchFn = vi.fn(
			async () =>
				({
					ok: false,
					status: 404,
					headers: new Headers(),
					body: null,
					json: async () => {
						throw new SyntaxError('not json');
					}
				}) as unknown as Response
		);
		const logs = new LogsController({
			fetchFn: fetchFn as unknown as typeof fetch,
			sleepFn: async () => undefined
		});
		render(LogsRoute, { props: { logs, mode: 'server' as const } });
		expect(await screen.findByText(/not found at this origin \(status 404\)/)).toBeTruthy();
		expect(logs.status).toBe('error');
		expect(fetchFn).toHaveBeenCalledTimes(1);
		expect((screen.getByLabelText('Filter shown logs') as HTMLInputElement).disabled).toBe(true);
	});

	it('diagnostics route keeps the plain disabled explanation in server mode', async () => {
		const fetchFn = vi.fn(
			async () =>
				({
					ok: false,
					status: 503,
					headers: new Headers(),
					body: null,
					json: async () => ({
						error: {
							code: 'obs_disabled',
							message: 'Log streaming is not enabled on this server.'
						}
					})
				}) as unknown as Response
		);
		const metrics = new MetricsController({
			fetchFn: fetchFn as unknown as typeof fetch
		});
		render(DiagnosticsRoute, { props: { metrics, mode: 'server' as const } });
		expect(await screen.findByText('Log streaming is not enabled on this server.')).toBeTruthy();
		expect(screen.getByLabelText('Range')).toBeTruthy();
		// The diagnostics tabs carry real selection state, not just fill.
		expect(screen.getByRole('tab', { name: 'Metrics' }).getAttribute('aria-selected')).toBe('true');
		expect(screen.getByRole('tab', { name: 'Traces' }).getAttribute('aria-selected')).toBe('false');
		expect(screen.getByRole('tab', { name: 'Errors' }).getAttribute('aria-selected')).toBe('false');
	});
});
