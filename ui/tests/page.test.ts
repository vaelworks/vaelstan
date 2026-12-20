import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AppShell from '#lib/components/app/AppShell.svelte';
import AppearanceRoute from '#lib/components/appearance/AppearanceRoute.svelte';

/**
 * The former single-page workspace now lives in the persistent shell
 * layout; the `/` route page itself only carries the title while the
 * shell keeps the editor mounted. These tests render the shell at `/`.
 */
function renderShell(props: { pathname?: string; mode?: 'server' | 'static' } = {}) {
	return render(AppShell, { props: { pathname: '/', ...props } });
}

const SAVED_KEY = 'app-standards:sample-workspace:saved-files:v1';

function editor(): HTMLTextAreaElement {
	return screen.getByLabelText(/Editing /) as HTMLTextAreaElement;
}

describe('sample workspace page', () => {
	beforeEach(() => {
		// jsdom cannot measure layout for the rich editors; pin the
		// textarea engine, which serves the same handle contract.
		localStorage.setItem('app-standards:sample-workspace:editor-engine:v1', 'textarea');
	});

	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('opens the bundled README in the editor', () => {
		renderShell();
		expect(editor().getAttribute('aria-label')).toBe('Editing README.md');
		expect(editor().value).toContain('# fieldnotes');
		expect(screen.getByText('Local server mode')).toBeTruthy();
	});

	it('has no axe violations', async () => {
		const { container } = renderShell();
		const results = await axe(container);
		expect(results.violations).toEqual([]);
	});

	it('switches files and keeps per-file drafts', async () => {
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: 'src/lib/search.ts' }));
		expect(editor().getAttribute('aria-label')).toBe('Editing src/lib/search.ts');

		await fireEvent.input(editor(), { target: { value: '// edited draft\n' } });
		expect(screen.getAllByText('Unsaved').length).toBeGreaterThan(0);

		await fireEvent.click(screen.getByRole('button', { name: 'README.md' }));
		await fireEvent.click(screen.getByRole('button', { name: /src\/lib\/search\.ts/ }));
		expect(editor().value).toBe('// edited draft\n');
	});

	it('saves edits to browser storage and clears the dirty state', async () => {
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'saved text\n' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		const saved = JSON.parse(localStorage.getItem(SAVED_KEY) ?? '{}') as Record<string, string>;
		expect(saved['README.md']).toBe('saved text\n');
		expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(true);
	});

	it('saves with Ctrl+S', async () => {
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'shortcut save\n' } });
		await fireEvent.keyDown(window, { key: 's', ctrlKey: true });

		const saved = JSON.parse(localStorage.getItem(SAVED_KEY) ?? '{}') as Record<string, string>;
		expect(saved['README.md']).toBe('shortcut save\n');
	});

	it('surfaces storage failures and keeps the draft', async () => {
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'unsavable\n' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));

		expect(screen.getByRole('alert').textContent).toMatch(/Could not save README\.md/);
		expect(editor().value).toBe('unsavable\n');
	});

	it('searches literally and jumps to the match', async () => {
		renderShell();
		await fireEvent.click(screen.getByRole('tab', { name: 'Search' }));
		await fireEvent.input(screen.getByLabelText('Search workspace files'), {
			target: { value: 'literal' }
		});

		expect(screen.getByText(/matches in/)).toBeTruthy();
		const results = screen.getByRole('list', { name: 'Search results' });
		const first = within(results).getAllByRole('button')[0];
		await fireEvent.click(first);

		expect(editor().getAttribute('aria-label')).toMatch(/Editing /);
		expect(editor().selectionStart).toBeGreaterThan(0);
	});

	it('global settings cog opens the global sheet, toggles persist, and returns focus', async () => {
		const { container } = renderShell();
		const cog = container.querySelector<HTMLElement>('#global-settings-cog');
		expect(cog).toBeTruthy();
		await fireEvent.click(cog as HTMLElement);
		const sheet = await vi.waitFor(() => {
			const found = document.querySelector('[data-vael-part="global-settings"]');
			expect(found).toBeTruthy();
			return found as HTMLElement;
		});
		// Genuine app-wide controls, distinct from personal settings and
		// from the read-only defaults preview.
		const artworkSwitch = within(sheet).getByRole('switch', { name: /Decorative artwork/ });
		const statusSwitch = within(sheet).getByRole('switch', { name: /Status bar/ });
		expect(artworkSwitch.getAttribute('aria-checked')).toBe('true');
		expect(statusSwitch.getAttribute('aria-checked')).toBe('true');
		expect(within(sheet).queryByText(/Density/)).toBeNull();

		// Status bar off: footer leaves visual layout (sr-only) but its
		// accessible text stays in the tree.
		await fireEvent.click(statusSwitch);
		await vi.waitFor(() => {
			const footer = container.querySelector('[data-vael-part="status"]');
			expect(footer?.className).toContain('sr-only');
			expect(footer?.textContent).toContain('All files saved');
		});

		// Artwork off persists under the app-settings key (separate from
		// the personal-settings key).
		await fireEvent.click(artworkSwitch);
		await vi.waitFor(() => {
			const stored = JSON.parse(
				localStorage.getItem('app-standards:sample-workspace:app-settings:v1') ?? '{}'
			) as Record<string, unknown>;
			expect(stored.decorativeArtwork).toBe(false);
			expect(stored.showStatusBar).toBe(false);
		});

		await fireEvent.keyDown(document, { key: 'Escape' });
		await vi.waitFor(() => {
			expect(document.querySelector('[data-vael-part="global-settings"]')).toBeNull();
		});
		expect(document.activeElement?.id).toBe('global-settings-cog');
	});

	it('marks shell regions with stable data-vael-part hooks', async () => {
		const { container } = renderShell();
		const part = (name: string) => container.querySelector(`[data-vael-part="${name}"]`);
		expect(part('shell')).toBeTruthy();
		expect(part('app-header')).toBeTruthy();
		expect(part('navigator')).toBeTruthy();
		expect(part('editor')?.contains(editor())).toBe(true);
		expect(part('status')?.textContent).toContain('Ln 1');
		expect(part('account-trigger')).toBeTruthy();
		expect(part('theme-rail')).toBeNull();
		expect(part('appearance-dialog')).toBeNull();
	});

	it('searches the appearance picker, applies a theme, and keeps the draft', async () => {
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across themes\n' } });

		// The picker no longer sits in the slim header; it lives in
		// Personal settings (and on the Appearance view, tested in
		// views.test.ts). Same component, same apply/store behaviour.
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		const sheet = document.querySelector('[data-vael-part="personal-settings"]') as HTMLElement;
		await fireEvent.click(within(sheet).getByRole('button', { name: /Appearance:/ }));
		const dialog = document.querySelector('[data-vael-part="appearance-dialog"]');
		expect(dialog).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Choose a theme', level: 2 })).toBeTruthy();

		await fireEvent.input(screen.getByLabelText('Search themes'), {
			target: { value: 'cobalt' }
		});
		const cobalt = await screen.findByText('Midnight Cobalt');
		expect(screen.queryByText('Shades of Jade')).toBeNull();

		// Selecting stages the choice; nothing applies until Apply theme.
		await fireEvent.click(cobalt);
		expect(document.documentElement.hasAttribute('data-vael-theme')).toBe(false);
		await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));
		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('midnight-cobalt');
		expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
		expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
			'midnight-cobalt'
		);
		expect(editor().value).toBe('draft kept across themes\n');
	});

	it('appearance picker has no axe violations when open', async () => {
		render(AppearanceRoute);
		await fireEvent.click(screen.getByRole('button', { name: /Appearance:/ }));
		expect(await screen.findByLabelText('Search themes')).toBeTruthy();
		const dialog = document.querySelector('[data-vael-part="appearance-dialog"]');
		const results = await axe(dialog as HTMLElement);
		expect(results.violations).toEqual([]);
	});

	it('shows the labelled editor picker with the active engine', () => {
		renderShell();
		const picker = screen.getByRole('combobox', { name: /Editor engine:/ });
		expect(picker.textContent).toContain('Plain text');
		expect(screen.getByText('Editor', { selector: 'label' })).toBeTruthy();
	});

	it('Shift+Tab in plain text does not replace the selection', async () => {
		renderShell();
		const area = editor();
		await fireEvent.input(area, { target: { value: 'alpha beta\n' } });
		area.focus();
		area.setSelectionRange(0, 5);

		// Reverse traversal must fall through to the native focus move:
		// not prevented, buffer untouched, selection untouched.
		const event = new KeyboardEvent('keydown', {
			key: 'Tab',
			shiftKey: true,
			bubbles: true,
			cancelable: true
		});
		area.dispatchEvent(event);
		expect(event.defaultPrevented).toBe(false);
		expect(area.value).toBe('alpha beta\n');
		expect(area.selectionStart).toBe(0);
		expect(area.selectionEnd).toBe(5);
	});

	it('plain-text Tab indents, and Escape exits to the editor controls untouched', async () => {
		renderShell();
		const area = editor();
		await fireEvent.input(area, { target: { value: 'alpha beta\n' } });
		area.focus();
		area.setSelectionRange(6, 6);

		await fireEvent.keyDown(area, { key: 'Tab' });
		expect(area.value).toBe('alpha   beta\n');
		expect(area.selectionStart).toBe(8);

		// Visible hint + programmatic description of the escape hatch,
		// and a focus ring that survives the textarea's removed outline.
		expect(screen.getByText('Esc to editor controls')).toBeTruthy();
		expect(area.getAttribute('aria-describedby')).toBe('editor-escape-hint');
		expect(area.className).toContain('focus-visible:outline-[var(--vael-focus-ring)]');

		area.focus();
		await fireEvent.keyDown(area, { key: 'Escape' });
		expect(document.activeElement).toBe(screen.getByRole('combobox', { name: /Editor engine:/ }));
		expect(area.value).toBe('alpha   beta\n');
	});

	it('marks the selected tab and current file, with undimmed inactive labels', async () => {
		renderShell();
		const filesTab = screen.getByRole('tab', { name: 'Files' });
		const searchTab = screen.getByRole('tab', { name: 'Search' });
		expect(filesTab.getAttribute('aria-selected')).toBe('true');
		expect(searchTab.getAttribute('aria-selected')).toBe('false');
		for (const tab of [filesTab, searchTab]) {
			// Inactive labels are the secondary text token at full opacity
			// (≥4.5:1 on every Astra surface), never a /60 foreground blend;
			// selection is keyed on the rendered aria-selected attribute.
			expect(tab.className).toContain('text-[var(--vael-text-secondary)]');
			expect(tab.className).not.toContain('text-foreground/60');
			expect(tab.className).toContain('aria-selected:text-[var(--vael-text-primary)]');
			expect(tab.className).toContain('aria-selected:font-semibold');
			// Exactly one indicator: the square-ended ::after rule, never
			// an inset shadow (its curved ends read as a second border)
			// and never both at once.
			expect(tab.className).not.toContain('shadow-[inset_0_-2px_0');
			expect(tab.className).not.toContain('aria-selected:shadow-');
			expect(tab.className).toContain('after:absolute');
			expect(tab.className).toContain('after:opacity-0');
			expect(tab.className).toContain('after:rounded-none');
			expect(tab.className).toContain('after:bg-[var(--vael-accent-text)]');
			expect(tab.className).toContain(
				'group-data-[orientation=horizontal]/tabs:aria-selected:rounded-b-none'
			);
			expect(tab.className).toContain('group-data-[orientation=horizontal]/tabs:after:inset-x-0');
			expect(tab.className).toContain('group-data-[orientation=horizontal]/tabs:after:bottom-0');
			expect(tab.className).toContain('group-data-[orientation=horizontal]/tabs:after:h-0.5');
			expect(tab.className).toContain(
				'group-data-[orientation=horizontal]/tabs:aria-selected:after:opacity-100'
			);
			// Regression for the invisible-rule bug: the orientation
			// selectors must key on the attribute Bits actually renders
			// (`data-orientation` on the tabs root) paired with `group/tabs`,
			// never on `data-horizontal`/`data-vertical`, which Bits never emits
			// (the ::after then computes opacity 0 / height 0 in a
			// real browser even though the classes look right here).
			const tabsRoot = tab.closest('[data-slot="tabs"]');
			expect(tabsRoot?.getAttribute('data-orientation')).toBe('horizontal');
			expect(tabsRoot?.className).toContain('group/tabs');
			expect(tab.className).not.toContain('group-data-horizontal/tabs:');
			expect(tab.className).not.toContain('group-data-vertical/tabs:');
			expect(tab.className).toContain('forced-colors:after:bg-[Highlight]');
			expect(tab.className).not.toContain('data-active:');
		}

		// Switching to Search moves aria-selected so the straight ::after
		// rule transfers cleanly to the newly active trigger.
		await fireEvent.click(searchTab);
		expect(searchTab.getAttribute('aria-selected')).toBe('true');
		expect(filesTab.getAttribute('aria-selected')).toBe('false');
		await fireEvent.click(filesTab);
		expect(filesTab.getAttribute('aria-selected')).toBe('true');

		const current = screen.getByRole('button', { name: 'README.md' });
		expect(current.getAttribute('aria-current')).toBe('true');
		const marker = current.querySelector('[data-vael-current-marker="true"]');
		expect(marker?.className).toContain('bg-[var(--vael-accent-text)]');
		expect(marker?.className).toContain('w-[3px]');

		const inactive = screen.getByRole('button', { name: 'src/lib/search.ts' });
		expect(inactive.getAttribute('aria-current')).toBeNull();
		// Space for the marker is reserved on every row, and hover uses
		// the surface tone so it cannot imitate the accent selection.
		const reserved = [...inactive.querySelectorAll('span')].find((span) =>
			span.className.includes('w-[3px]')
		);
		expect(reserved?.className).toContain('bg-transparent');
		expect(current.className).toContain('hover:bg-[var(--vael-bg-surface)]');
		expect(current.className).not.toContain('hover:bg-accent');
	});

	it('shows a 44px top-right account trigger with a 32px local avatar', () => {
		renderShell();
		const trigger = screen.getByRole('button', { name: /Account menu for Local user/ });
		expect(trigger.getAttribute('data-vael-part')).toBe('account-trigger');
		const avatar = trigger.querySelector('[data-vael-avatar]');
		expect(avatar).toBeTruthy();
		const image = trigger.querySelector('img');
		expect(image?.getAttribute('width')).toBe('32');
		expect(image?.getAttribute('height')).toBe('32');
		expect(image?.getAttribute('src')).toMatch(/^\/avatars-party-v1\/[a-z-]+\.webp$/);
	});

	it('edits the profile name and portrait and persists them', async () => {
		localStorage.setItem(
			'app-standards:sample-workspace:personal-settings:v1',
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Local user',
				avatarOverride: null,
				density: 'comfortable',
				motion: 'system'
			})
		);
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across profile\n' } });

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		const dialog = document.querySelector('[data-vael-part="profile-dialog"]');
		expect(dialog).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Profile' })).toBeTruthy();

		await fireEvent.input(screen.getByLabelText('Display name'), {
			target: { value: 'Ada Lovelace' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for Ada Lovelace/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		await fireEvent.click(screen.getByRole('button', { name: /Use portrait Jarl/ }));

		const stored = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		expect(stored.displayName).toBe('Ada Lovelace');
		expect(stored.avatarOverride).toBe('party-viking-jarl');
		expect(editor().value).toBe('draft kept across profile\n');

		await fireEvent.click(screen.getByRole('button', { name: 'Reset to assigned portrait' }));
		const afterReset = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		expect(afterReset.avatarOverride).toBeNull();
	});

	it('lists the party portraits first and persists a picked party portrait', async () => {
		const settingsKey = 'app-standards:sample-workspace:personal-settings:v1';
		localStorage.setItem(
			settingsKey,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: null,
				density: 'comfortable',
				motion: 'system'
			})
		);
		const { unmount } = renderShell();

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for Ada Lovelace/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));

		// The party group is labelled and comes before the existing groups;
		// every party option is a labelled 44px-class toggle button.
		const partyGroup = screen.getByRole('group', { name: 'Party portraits' });
		expect(screen.getByRole('group', { name: 'Vikings' })).toBeTruthy();
		const partyButton = screen.getByRole('button', { name: /Use portrait Sky Pirate/ });
		const shieldmaidenButton = screen.getByRole('button', { name: /Use portrait Shieldmaiden/ });
		expect(
			partyGroup.compareDocumentPosition(shieldmaidenButton) & Node.DOCUMENT_POSITION_FOLLOWING
		).toBeTruthy();
		expect(partyButton.getAttribute('data-vael-avatar-option')).toBe('party-sky-pirate');
		// The four goblin specialists sit adjacent in the party group, with
		// the Coin Merchant crop under the party-goblin id.
		const optionIds = [...partyGroup.querySelectorAll('[data-vael-avatar-option]')].map((el) =>
			el.getAttribute('data-vael-avatar-option')
		);
		expect(optionIds).toHaveLength(19);
		expect(optionIds.slice(13, 17)).toEqual([
			'party-goblin',
			'party-demolition-expert',
			'party-spark-artificer',
			'party-dragon-torch-tinkerer'
		]);
		const demolitionButton = screen.getByRole('button', {
			name: /Use portrait Demolition Expert/
		});
		expect(demolitionButton.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-demolition-expert.webp'
		);
		expect(partyButton.getAttribute('aria-pressed')).toBe('false');
		expect(partyButton.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-sky-pirate.webp'
		);

		await fireEvent.click(partyButton);
		expect(screen.getByText('Portrait you picked: Sky Pirate')).toBeTruthy();
		expect(partyButton.getAttribute('aria-pressed')).toBe('true');
		const stored = JSON.parse(localStorage.getItem(settingsKey) ?? '{}') as Record<string, unknown>;
		expect(stored.avatarOverride).toBe('party-sky-pirate');

		// Reloading keeps the party portrait on the trigger.
		unmount();
		renderShell();
		const trigger = screen.getByRole('button', { name: /Account menu for Ada Lovelace/ });
		expect(trigger.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-sky-pirate'
		);
		expect(trigger.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-sky-pirate.webp'
		);

		// An existing saved portrait still clears back to the assigned one.
		await fireEvent.click(trigger);
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		await fireEvent.click(screen.getByRole('button', { name: 'Reset to assigned portrait' }));
		expect(screen.getByText('Portrait assigned to this local profile: Navigator')).toBeTruthy();
	});

	it('moves between portraits with arrow keys without selecting until activation', async () => {
		const settingsKey = 'app-standards:sample-workspace:personal-settings:v1';
		localStorage.setItem(
			settingsKey,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: null,
				density: 'comfortable',
				motion: 'system'
			})
		);
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for Ada Lovelace/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));

		const byId = (id: string) =>
			document.querySelector<HTMLElement>(`[data-vael-avatar-option="${id}"]`)!;
		const options = [...document.querySelectorAll<HTMLElement>('[data-vael-avatar-option]')];

		// One tab stop for the whole grid, initially on the selected portrait
		// (Navigator for local-test-id in the current catalog).
		expect(options).toHaveLength(28);
		expect(options.filter((el) => el.tabIndex === 0)).toEqual([byId('party-viking-navigator')]);
		expect(byId('party-airship-engineer').tabIndex).toBe(-1);
		expect(byId('party-viking-navigator').getAttribute('aria-pressed')).toBe('true');

		const navigatorButton = byId('party-viking-navigator');
		navigatorButton.focus();
		expect(document.activeElement).toBe(navigatorButton);

		// ArrowRight moves focus only: selection and storage are untouched.
		await fireEvent.keyDown(navigatorButton, { key: 'ArrowRight' });
		expect(document.activeElement).toBe(byId('party-viking-raider'));
		expect(byId('party-viking-raider').tabIndex).toBe(0);
		expect(navigatorButton.tabIndex).toBe(-1);
		expect(byId('party-viking-raider').getAttribute('aria-pressed')).toBe('false');
		expect(byId('party-viking-navigator').getAttribute('aria-pressed')).toBe('true');
		expect(JSON.parse(localStorage.getItem(settingsKey) ?? '{}').avatarOverride).toBeNull();
		expect(screen.getByText('Portrait assigned to this local profile: Navigator')).toBeTruthy();

		// ArrowDown at the bottom of the last group stays put.
		await fireEvent.keyDown(byId('party-viking-raider'), { key: 'ArrowDown' });
		expect(document.activeElement).toBe(byId('party-viking-raider'));

		// ArrowUp crosses into the previous group at the clamped column
		// (party's last row holds only Sky Pirate).
		await fireEvent.keyDown(byId('party-viking-raider'), { key: 'ArrowUp' });
		expect(document.activeElement).toBe(byId('party-sky-pirate'));

		// Left/Right cross the group boundary in grid order.
		await fireEvent.keyDown(byId('party-sky-pirate'), { key: 'ArrowRight' });
		expect(document.activeElement).toBe(byId('party-viking-jarl'));
		await fireEvent.keyDown(byId('party-viking-jarl'), { key: 'ArrowLeft' });
		expect(document.activeElement).toBe(byId('party-sky-pirate'));

		// ArrowDown from the party group's last row lands at the same column
		// (column 1) in the Vikings group's first row.
		await fireEvent.keyDown(byId('party-sky-pirate'), { key: 'ArrowDown' });
		expect(document.activeElement).toBe(byId('party-viking-jarl'));
		await fireEvent.keyDown(byId('party-viking-jarl'), { key: 'ArrowUp' });
		expect(document.activeElement).toBe(byId('party-sky-pirate'));

		// Activation (Enter/Space native button click) is what selects.
		await fireEvent.click(byId('party-sky-pirate'));
		expect(byId('party-sky-pirate').getAttribute('aria-pressed')).toBe('true');
		expect(JSON.parse(localStorage.getItem(settingsKey) ?? '{}').avatarOverride).toBe(
			'party-sky-pirate'
		);
		expect(options.filter((el) => el.tabIndex === 0)).toEqual([byId('party-sky-pirate')]);
	});

	it('persists a picked goblin specialist portrait across reload', async () => {
		const settingsKey = 'app-standards:sample-workspace:personal-settings:v1';
		localStorage.setItem(
			settingsKey,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: null,
				density: 'comfortable',
				motion: 'system'
			})
		);
		const { unmount } = renderShell();

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for Ada Lovelace/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		await fireEvent.click(screen.getByRole('button', { name: /Use portrait Coin Merchant/ }));
		expect(screen.getByText('Portrait you picked: Coin Merchant')).toBeTruthy();

		unmount();
		renderShell();
		const trigger = screen.getByRole('button', { name: /Account menu for Ada Lovelace/ });
		expect(trigger.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-goblin'
		);
		expect(trigger.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-goblin.webp'
		);
		const stored = JSON.parse(localStorage.getItem(settingsKey) ?? '{}') as Record<string, unknown>;
		expect(stored.avatarOverride).toBe('party-goblin');
	});

	it('migrates a stored retired portrait override to its successor and keeps it across reload', async () => {
		const settingsKey = 'app-standards:sample-workspace:personal-settings:v1';
		localStorage.setItem(
			settingsKey,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: 'griffin',
				density: 'comfortable',
				motion: 'system'
			})
		);
		const { unmount } = renderShell();
		const trigger = screen.getByRole('button', { name: /Account menu for Ada Lovelace/ });
		expect(trigger.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-viking-shield-captain'
		);
		expect(trigger.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-viking-shield-captain.webp'
		);
		// The stored retired id is only rewritten on the next commit.
		expect(JSON.parse(localStorage.getItem(settingsKey) ?? '{}').avatarOverride).toBe('griffin');

		unmount();
		renderShell();
		const reloaded = screen.getByRole('button', { name: /Account menu for Ada Lovelace/ });
		expect(reloaded.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-viking-shield-captain'
		);
		await fireEvent.click(reloaded);
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		expect(screen.getByText('Portrait you picked: Shield Captain')).toBeTruthy();
		// Committing an unrelated edit persists the canonical successor id.
		await fireEvent.input(screen.getByLabelText('Display name'), { target: { value: 'Ada L' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
		expect(JSON.parse(localStorage.getItem(settingsKey) ?? '{}').avatarOverride).toBe(
			'party-viking-shield-captain'
		);
	});

	it('migrates a stored legacy portrait override to its current successor, persists it on the next commit, and resets to the assigned portrait', async () => {
		const settingsKey = 'app-standards:sample-workspace:personal-settings:v1';
		localStorage.setItem(
			settingsKey,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: 'viking-skald',
				density: 'compact',
				motion: 'allowed',
				skin: 'halloween',
				skinMotionAllowed: true
			})
		);
		const { unmount } = renderShell();

		// The legacy override migrates to its current successor on load
		// (viking-skald -> wandering-bard -> party-viking-skald): the trigger
		// shows it, and it is the only portrait loaded before the picker opens.
		const trigger = screen.getByRole('button', { name: /Account menu for Ada Lovelace/ });
		expect(trigger.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-viking-skald'
		);
		expect(trigger.querySelector('img')?.getAttribute('src')).toBe(
			'/avatars-party-v1/party-viking-skald.webp'
		);
		expect(document.querySelectorAll('img[src^="/avatars-party-v1/"]')).toHaveLength(1);

		await fireEvent.click(trigger);
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		expect(screen.getByText('Portrait you picked: Skald')).toBeTruthy();
		const current = screen.getByRole('button', { name: /Use portrait Skald/ });
		expect(current.getAttribute('aria-pressed')).toBe('true');

		// An unrelated commit (saving the name) persists the canonical id
		// and preserves the other stored preferences. The legacy skin
		// fields drop out of the settings JSON on this commit: the v2
		// theme migration already consumed them into the theme key.
		await fireEvent.input(screen.getByLabelText('Display name'), {
			target: { value: 'Ada L' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
		let stored = JSON.parse(localStorage.getItem(settingsKey) ?? '{}') as Record<string, unknown>;
		expect(stored.avatarOverride).toBe('party-viking-skald');
		expect(stored.localId).toBe('local-test-id');
		expect(stored.density).toBe('compact');
		expect(stored.motion).toBe('allowed');
		expect(stored.skin).toBeUndefined();
		expect(stored.skinMotionAllowed).toBeUndefined();
		expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
			'halloween'
		);

		// Reloading keeps the migrated portrait (no migration loop).
		unmount();
		renderShell();
		const reloaded = screen.getByRole('button', { name: /Account menu for Ada L/ });
		expect(reloaded.querySelector('[data-vael-avatar]')?.getAttribute('data-vael-avatar')).toBe(
			'party-viking-skald'
		);

		// Reset clears the override persistently and returns to the
		// portrait assigned to this local id in the current catalog
		// (slot 23 of 28 for local-test-id: Navigator).
		await fireEvent.click(reloaded);
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		await fireEvent.click(screen.getByRole('button', { name: 'Reset to assigned portrait' }));
		stored = JSON.parse(localStorage.getItem(settingsKey) ?? '{}') as Record<string, unknown>;
		expect(stored.avatarOverride).toBeNull();
		expect(stored.density).toBe('compact');
		expect(screen.getByText('Portrait assigned to this local profile: Navigator')).toBeTruthy();
	});

	it('keeps a newly picked portrait for the tab and shows the storage error when saving is denied', async () => {
		localStorage.setItem(
			'app-standards:sample-workspace:personal-settings:v1',
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada Lovelace',
				avatarOverride: 'viking-skald',
				density: 'comfortable',
				motion: 'system',
				skin: 'professional',
				skinMotionAllowed: false
			})
		);
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for Ada Lovelace/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));

		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		await fireEvent.click(screen.getByRole('button', { name: /Use portrait Sky Pirate/ }));

		// The pick applies for this tab and the failure is surfaced; the
		// stored value is untouched (still the legacy id).
		expect(screen.getByRole('alert').textContent).toMatch(/Personal settings could not be saved/);
		expect(screen.getByText('Portrait you picked: Sky Pirate')).toBeTruthy();
		const stored = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		expect(stored.avatarOverride).toBe('viking-skald');
	});

	it('opens personal settings and applies density without touching drafts', async () => {
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across settings\n' } });

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		const sheet = document.querySelector('[data-vael-part="personal-settings"]');
		expect(sheet).toBeTruthy();
		expect(screen.getByRole('heading', { name: 'Personal settings' })).toBeTruthy();
		expect(screen.getByText('Theme', { selector: 'h3' })).toBeTruthy();

		await fireEvent.click(screen.getByRole('radio', { name: 'Compact' }));
		expect(document.documentElement.getAttribute('data-vael-density')).toBe('compact');
		const stored = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		expect(stored.density).toBe('compact');
		expect(editor().value).toBe('draft kept across settings\n');
	});

	it('defaults to the system preference with no theme art and no skin attributes', () => {
		const { container } = renderShell();
		const shell = container.querySelector('[data-vael-part="shell"]');
		expect(shell?.hasAttribute('data-vael-skin')).toBe(false);
		expect(document.documentElement.hasAttribute('data-vael-skin')).toBe(false);
		expect(container.querySelector('img[src^="/skins/"]')).toBeNull();
		expect(container.querySelector('[data-vael-part="theme-rail"]')).toBeNull();
		expect(container.querySelector('[data-vael-part="theme-backdrop"]')).toBeNull();
	});

	it('chooses Christmas as one whole theme: own palette, structure, and only its art; drafts kept', async () => {
		const { container, unmount } = renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across whole themes\n' } });

		// The header enamel sign is the sole selector; staging changes
		// nothing until Apply theme commits the one preference.
		await fireEvent.click(screen.getByRole('button', { name: /Appearance:/ }));
		await fireEvent.input(screen.getByLabelText('Search themes'), {
			target: { value: 'Christmas' }
		});
		await fireEvent.click(await screen.findByText('Christmas'));
		expect(document.documentElement.hasAttribute('data-vael-theme')).toBe(false);
		await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));

		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('winter-yuletide');
		expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
		expect(document.documentElement.hasAttribute('data-vael-skin')).toBe(false);
		// Classic Christmas carries localized trim only: no panorama
		// backdrop and no rail art; the jewel-lights nav strip is present.
		expect(container.querySelector('[data-vael-part="theme-backdrop"] img')).toBeNull();
		expect(container.querySelector('[data-vael-part="theme-rail"] img')).toBeNull();
		expect(
			container.querySelector('[data-vael-part="holiday-nav-trim"]')?.getAttribute('style')
		).toContain('/skins-trim/winter-yuletide/jewel-lights.svg');
		expect(container.querySelector('img[src*="halloween"]')).toBeNull();
		expect(container.querySelector('img[src*="storybook"]')).toBeNull();
		expect(editor().value).toBe('draft kept across whole themes\n');

		expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
			'winter-yuletide'
		);
		const stored = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		// Personal settings carry no independent skin choice any more.
		expect('skin' in stored).toBe(false);
		expect('skinMotionAllowed' in stored).toBe(false);

		// No independent skin control exists on either appearance surface.
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		const sheet = document.querySelector('[data-vael-part="personal-settings"]') as HTMLElement;
		expect(within(sheet).queryByText('Visual style')).toBeNull();
		expect(within(sheet).queryByRole('radio', { name: /Winter Yuletide/ })).toBeNull();
		expect(within(sheet).queryByRole('radio', { name: /Halloween/ })).toBeNull();

		unmount();
		const again = renderShell();
		await vi.waitFor(() => {
			expect(document.documentElement.getAttribute('data-vael-theme')).toBe('winter-yuletide');
		});
		expect(again.container.querySelector('[data-vael-part="theme-backdrop"] img')).toBeNull();
		expect(
			again.container.querySelector('[data-vael-part="holiday-nav-trim"]')?.getAttribute('style')
		).toContain('/skins-trim/winter-yuletide/jewel-lights.svg');
	});

	it('rapid whole-theme switches leave only the last theme applied, with its editor follow paper', async () => {
		const { container } = renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across rapid switches\n' } });

		async function applyTheme(label: string): Promise<void> {
			await fireEvent.click(screen.getByRole('button', { name: /Appearance:/ }));
			await fireEvent.input(screen.getByLabelText('Search themes'), {
				target: { value: label }
			});
			await fireEvent.click(await screen.findByText(label));
			await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));
		}

		await applyTheme('Halloween');
		await applyTheme('Christmas');
		// Follow under Christmas resolves to the paper recipe automatically.
		await vi.waitFor(() => {
			expect(
				container.querySelector('[data-editor-palette="christmas-paper-follow"]')
			).toBeTruthy();
		});
		await applyTheme('Shades of Jade');

		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('shades-of-jade');
		expect(container.querySelector('img[src^="/skins/"]')).toBeNull();
		expect(editor().value).toBe('draft kept across rapid switches\n');
	});

	it('keeps the same editor and navigator nodes, draft, and caret across right-files themes', async () => {
		const { container } = renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across layouts\n' } });
		editor().setSelectionRange(6, 6);
		const before = editor();
		const panelBefore = container.querySelector('[data-vael-part="navigator-panel"]');

		async function applyTheme(label: string): Promise<void> {
			await fireEvent.click(screen.getByRole('button', { name: /Appearance:/ }));
			await fireEvent.input(screen.getByLabelText('Search themes'), {
				target: { value: label }
			});
			await fireEvent.click(await screen.findByText(label));
			await fireEvent.click(screen.getByRole('button', { name: 'Apply theme' }));
		}

		// St Patrick's and Pixel Chronicle move the navigator to the
		// right in the DOM; the editor node itself must not remount.
		await applyTheme("St Patrick's");
		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('st-patricks');
		expect(editor()).toBe(before);
		expect(editor().value).toBe('draft kept across layouts\n');
		expect(editor().selectionStart).toBe(6);
		// One stable navigator DOM node in every theme (visual right
		// placement is CSS order only; reading/tab order never changes).
		expect(container.querySelector('[data-vael-part="navigator-panel"]')).toBe(panelBefore);

		await applyTheme('Pixel Chronicle');
		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('pixel-chronicle');
		expect(editor()).toBe(before);
		expect(editor().value).toBe('draft kept across layouts\n');
		expect(container.querySelector('[data-vael-part="navigator-panel"]')).toBe(panelBefore);

		await applyTheme('Shades of Jade');
		expect(document.documentElement.getAttribute('data-vael-theme')).toBe('shades-of-jade');
		expect(editor()).toBe(before);
		expect(container.querySelector('img[src^="/skins/"]')).toBeNull();
	});

	it('lets plain-text gutter numbers inherit the editor gutter ink', async () => {
		localStorage.setItem('app-standards:sample-workspace:theme-preference:v2', 'winter-yuletide');
		const { container } = renderShell();
		await vi.waitFor(() => {
			expect(
				container.querySelector('[data-editor-palette="christmas-paper-follow"]')
			).toBeTruthy();
		});
		const gutter = container.querySelector(
			'[data-vael-part="editor-surface"] div[aria-hidden="true"]'
		) as HTMLElement;
		const numbers = [...gutter.children] as HTMLElement[];
		expect(numbers.length).toBeGreaterThan(1);
		// No app-theme text colours on the numbers: they inherit the
		// gutter ink (paper #62432D on #EED5A6), current line by weight.
		for (const number of numbers) {
			expect(number.className).not.toContain('text-foreground');
			expect(number.className).not.toContain('text-muted-foreground');
		}
		expect(numbers[0].className).toContain('font-bold');
		expect(numbers[1].className).toContain('font-medium');
		expect(numbers[1].className).not.toContain('font-bold');
		expect(getComputedStyle(numbers[0]).color).toBe(getComputedStyle(gutter).color);
	});

	it('keeps the inactive workspace hidden and inert under forced colors, with plain structure', async () => {
		localStorage.setItem('app-standards:sample-workspace:theme-preference:v2', 'winter-yuletide');
		const originalMatchMedia = window.matchMedia;
		window.matchMedia = ((query: string) => ({
			matches: query.includes('forced-colors'),
			media: query,
			onchange: null,
			addEventListener: () => {},
			removeEventListener: () => {},
			addListener: () => {},
			removeListener: () => {},
			dispatchEvent: () => false
		})) as unknown as typeof window.matchMedia;
		try {
			const { container } = renderShell({ pathname: '/appearance' });
			const workspace = container.querySelector('[data-vael-part="workspace"]') as HTMLElement;
			// The persistent workspace stays hidden + inert on other
			// routes even in forced colors (never forced visible).
			expect(workspace.classList.contains('hidden')).toBe(true);
			expect((workspace as HTMLElement & { inert: boolean }).inert).toBe(true);
			expect(workspace.getAttribute('aria-hidden')).toBe('true');
			// Expressive structure is suppressed: plain content wrapper,
			// no framed-panel classes, no theme art in the DOM.
			const content = container.querySelector('[data-vael-part="content"]') as HTMLElement;
			expect(content.className).not.toContain('p-2');
			expect(container.querySelector('img[src^="/skins/"]')).toBeNull();
			// The stored preference itself is untouched.
			expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
				'winter-yuletide'
			);
		} finally {
			window.matchMedia = originalMatchMedia;
		}
	});

	it('keeps the textarea foreground/background pair together under the Christmas follow palette', async () => {
		localStorage.setItem('app-standards:sample-workspace:theme-preference:v2', 'winter-yuletide');
		const { container } = renderShell();
		await vi.waitFor(() => {
			expect(
				container.querySelector('[data-editor-palette="christmas-paper-follow"]')
			).toBeTruthy();
		});
		const surface = container.querySelector('[data-vael-part="editor-surface"]') as HTMLElement;
		const style = surface.getAttribute('style') ?? '';
		// The palette variables and the surface declarations must remain
		// separate declarations: a missing separator after the last
		// custom property swallows background-color into it, leaving
		// paper ink (#39231C) on the fir app surface at ~1.3:1.
		expect(style).toContain('--vael-editor-background: #FFF4D7;');
		expect(style).toContain('--vael-editor-error: #8B1530; background-color:');
		expect(style).toContain('color: var(--vael-editor-foreground');
	});

	it('migrates a legacy skin over the old colour on first load, preserving the profile', async () => {
		localStorage.setItem('app-standards:sample-workspace:theme-preference:v1', 'obsidian-amethyst');
		localStorage.setItem(
			'app-standards:sample-workspace:personal-settings:v1',
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada',
				avatarOverride: null,
				density: 'compact',
				motion: 'reduced',
				skin: 'halloween',
				skinMotionAllowed: true
			})
		);
		const { container } = renderShell();
		await vi.waitFor(() => {
			expect(document.documentElement.getAttribute('data-vael-theme')).toBe('halloween');
		});
		expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
		expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
			'halloween'
		);
		// Halloween trim: pumpkin-lights nav strip, no rail/scene art.
		expect(container.querySelector('[data-vael-part="theme-rail"] img')).toBeNull();
		expect(
			container.querySelector('[data-vael-part="holiday-nav-trim"]')?.getAttribute('style')
		).toContain('/skins-trim/halloween/pumpkin-lights.svg');
		// Profile fields survive migration untouched.
		const stored = JSON.parse(
			localStorage.getItem('app-standards:sample-workspace:personal-settings:v1') ?? '{}'
		) as Record<string, unknown>;
		// The stored JSON is only rewritten by a settings commit; the
		// migration itself never rewrites it.
		expect(stored.displayName).toBe('Ada');
		expect(stored.density).toBe('compact');
		expect(document.documentElement.getAttribute('data-vael-density')).toBe('compact');
	});

	it('retains high contrast over a legacy skin at migration, with no art', async () => {
		localStorage.setItem(
			'app-standards:sample-workspace:theme-preference:v1',
			'high-contrast-dark'
		);
		localStorage.setItem(
			'app-standards:sample-workspace:personal-settings:v1',
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Local user',
				avatarOverride: null,
				density: 'comfortable',
				motion: 'system',
				skin: 'halloween',
				skinMotionAllowed: true
			})
		);
		const { container } = renderShell();
		await vi.waitFor(() => {
			expect(document.documentElement.getAttribute('data-vael-theme')).toBe('high-contrast-dark');
		});
		expect(localStorage.getItem('app-standards:sample-workspace:theme-preference:v2')).toBe(
			'high-contrast-dark'
		);
		expect(container.querySelector('img[src^="/skins/"]')).toBeNull();
		expect(container.querySelector('[data-vael-part="theme-rail"]')).toBeNull();
		expect(container.querySelector('[data-vael-part="theme-backdrop"]')).toBeNull();
	});

	it('labels the application defaults preview as local-only with no permissions', async () => {
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Preview local defaults/ }));
		expect(document.querySelector('[data-vael-part="application-defaults-dialog"]')).toBeTruthy();
		expect(screen.getByRole('heading', { name: /Application defaults/ })).toBeTruthy();
		expect(screen.getByText(/grants no administrator access/)).toBeTruthy();
	});

	it('profile dialog has no axe violations when open', async () => {
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Profile/ }));
		expect(await screen.findByLabelText('Display name')).toBeTruthy();
		const dialog = document.querySelector('[data-vael-part="profile-dialog"]');
		expect(dialog).toBeTruthy();
		const results = await axe(dialog as HTMLElement);
		expect(results.violations).toEqual([]);
	});

	// The former Logs/Diagnostics toggle tests moved with the views:
	// server-mode disabled/terminal behaviour is asserted against the
	// route pages in views.test.ts, and static-mode behaviour there too.
	// What stays here is the shell contract those toggles used to prove:
	// real nav links, and drafts/caret surviving view changes.
	it('shows slim nav links for every view with the active route marked', () => {
		const { container } = renderShell();
		const links = [...container.querySelectorAll('nav[aria-label="Primary"] a')];
		expect(links.map((link) => link.getAttribute('href'))).toEqual([
			'/',
			'/logs',
			'/diagnostics',
			'/chat',
			'/dashboard',
			'/components',
			'/layouts/overview',
			'/appearance'
		]);
		expect(links.map((link) => link.textContent?.trim())).toEqual([
			'Editor',
			'Logs',
			'Diagnostics',
			'Chat',
			'Dashboard',
			'Components',
			'Layouts',
			'Appearance'
		]);
		expect(links[0].getAttribute('aria-current')).toBe('page');
		expect(links[1].getAttribute('aria-current')).toBeNull();
		for (const link of links) {
			expect(link.getAttribute('aria-expanded'), 'links are not toggles').toBeNull();
		}
	});

	it('marks Components current on the AI elements page', () => {
		const { container } = renderShell({ pathname: '/components/ai' });
		const components = [...container.querySelectorAll('nav[aria-label="Primary"] a')].find(
			(link) => link.getAttribute('href') === '/components'
		);
		expect(components?.textContent?.trim()).toBe('Components');
		expect(components?.getAttribute('aria-current')).toBe('page');
	});

	it('keeps the editor mounted with draft and caret when navigating away and back', async () => {
		const { container, rerender } = renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across views\n' } });
		editor().setSelectionRange(5, 5);

		await rerender({ pathname: '/logs' });
		// The workspace region is hidden and inert, not unmounted: the
		// same textarea node (draft + caret offset) is still in the DOM.
		const hiddenEditor = container.querySelector<HTMLTextAreaElement>(
			'textarea[aria-label^="Editing "]'
		);
		expect(hiddenEditor?.value).toBe('draft kept across views\n');
		expect(hiddenEditor?.selectionStart).toBe(5);
		expect(hiddenEditor?.closest('[aria-hidden="true"]')).toBeTruthy();

		await rerender({ pathname: '/' });
		expect(editor().value).toBe('draft kept across views\n');
		expect(editor().selectionStart).toBe(5);
	});

	it('chooses an editor palette in personal settings and keeps drafts and app theme', async () => {
		const { container, unmount } = renderShell();
		await fireEvent.input(editor(), { target: { value: 'draft kept across editor palettes\n' } });

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		const sheet = document.querySelector('[data-vael-part="personal-settings"]');
		expect(sheet).toBeTruthy();
		expect(screen.getByText('Editor palette', { selector: 'h3' })).toBeTruthy();
		const sample = document.querySelector('[data-vael-part="editor-palette-sample"]');
		expect(sample).toBeTruthy();
		expect(sample?.querySelector('[data-editor-token="string"]')).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: /Editor palette:/ }));
		const dialog = document.querySelector('[data-vael-part="editor-palette-dialog"]');
		expect(dialog).toBeTruthy();
		await fireEvent.input(screen.getByLabelText('Search editor palettes'), {
			target: { value: 'dracula' }
		});
		const attribution = document.querySelector('[data-vael-part="editor-palette-attribution"]');
		expect(attribution?.textContent).toContain('Dracula Theme');
		await fireEvent.click(await screen.findByText('Dracula', { selector: 'span' }));

		expect(localStorage.getItem('app-standards:sample-workspace:editor-palette:v1')).toBe(
			'dracula'
		);
		await vi.waitFor(() => {
			expect(
				container.querySelector('[data-editor-palette="dracula"]'),
				'editor surface follows the chosen palette'
			).toBeTruthy();
		});
		// Dracula string colour, straight from the registry token.
		const stringSpan = document.querySelector(
			'[data-vael-part="editor-palette-sample"] [data-editor-token="string"]'
		) as HTMLElement | null;
		expect(stringSpan?.style.color).toBe('rgb(241, 250, 140)');
		// Draft and app theme are untouched by the palette change.
		expect(editor().value).toBe('draft kept across editor palettes\n');
		expect(document.documentElement.hasAttribute('data-vael-theme')).toBe(false);
		expect(document.documentElement.hasAttribute('data-vael-skin')).toBe(false);

		unmount();
		const again = renderShell();
		await vi.waitFor(() => {
			expect(
				again.container.querySelector('[data-editor-palette="dracula"]'),
				'palette preference persists across renders'
			).toBeTruthy();
		});
	});

	it('forces application editor colours under a high-contrast theme but keeps the choice', async () => {
		localStorage.setItem(
			'app-standards:sample-workspace:theme-preference:v2',
			'high-contrast-dark'
		);
		localStorage.setItem('app-standards:sample-workspace:editor-palette:v1', 'dracula');
		const { container } = renderShell();
		await vi.waitFor(() => {
			expect(
				container.querySelector('[data-editor-palette="follow"]'),
				'high-contrast forces the application editor colours'
			).toBeTruthy();
		});
		// The stored choice itself is not rewritten.
		expect(localStorage.getItem('app-standards:sample-workspace:editor-palette:v1')).toBe(
			'dracula'
		);

		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		expect(screen.getByText(/high-contrast app theme is in use/i)).toBeTruthy();
		const stringSpan = document.querySelector(
			'[data-vael-part="editor-palette-sample"] [data-editor-token="string"]'
		) as HTMLElement | null;
		// The sample shows the application colours, not the overridden palette.
		expect(stringSpan?.style.color).not.toBe('rgb(241, 250, 140)');
	});

	it('editor palette picker has no axe violations when open', async () => {
		renderShell();
		await fireEvent.click(screen.getByRole('button', { name: /Account menu for/ }));
		await fireEvent.click(await screen.findByRole('menuitem', { name: /Personal settings/ }));
		await fireEvent.click(screen.getByRole('button', { name: /Editor palette:/ }));
		expect(await screen.findByLabelText('Search editor palettes')).toBeTruthy();
		const dialog = document.querySelector('[data-vael-part="editor-palette-dialog"]');
		expect(dialog).toBeTruthy();
		const results = await axe(dialog as HTMLElement);
		expect(results.violations).toEqual([]);
	});

	it('asks before discarding unsaved edits on reset', async () => {
		renderShell();
		await fireEvent.input(editor(), { target: { value: 'discard me\n' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Reset' }));

		expect(screen.getByRole('heading', { name: 'Discard unsaved changes?' })).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Discard changes' }));
		expect(editor().value).toContain('# fieldnotes');
	});
});
