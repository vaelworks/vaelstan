import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AppShell from '#lib/components/app/AppShell.svelte';
import { themeStructureId } from '#lib/theme-structure.js';

/**
 * Vaelstan shell: brand, collapsible primary rail, top-bar locations and
 * the optional details inspector. Sample file contents, storage keys for
 * existing state, and crate identity are unchanged by the rename.
 */
const NAV_COLLAPSED_KEY = 'vaelstan:sample-workspace:nav-collapsed:v1';

function renderShell(pathname = '/'): ReturnType<typeof render> {
	return render(AppShell, { props: { pathname, mode: 'static' as const } });
}

describe('Vaelstan shell', () => {
	beforeEach(() => {
		localStorage.setItem('vaelstan:sample-workspace:editor-engine:v1', 'textarea');
	});

	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
	});

	it('shows the Vaelstan brand in the primary rail with one nav list', () => {
		const { container } = renderShell();
		const rail = container.querySelector('[data-vael-part="primary-nav"]');
		expect(rail).toBeTruthy();
		expect(rail?.textContent).toContain('Vaelstan');
		// Exactly one desktop primary list; the mobile sheet is separate.
		const labels = [...rail!.querySelectorAll('a')].map((a) => a.getAttribute('aria-label'));
		expect(labels).toContain('Editor');
		expect(labels).toContain('Appearance');
		expect(screen.queryByText('fieldnotes', { selector: 'span' })).toBeNull();
	});

	it('collapse toggle flips aria-expanded, persists, and restores', async () => {
		renderShell();
		const toggle = screen.getByRole('button', { name: /Collapse navigation|Expand navigation/ });
		const expanded = toggle.getAttribute('aria-expanded') === 'true';
		await fireEvent.click(toggle);
		const next = screen.getByRole('button', { name: /Expand navigation|Collapse navigation/ });
		expect(next.getAttribute('aria-expanded')).toBe(String(!expanded));
		expect(next.getAttribute('aria-controls')).toBe('primary-navigation');
		// Stored value is navCollapsed (the inverse of aria-expanded).
		expect(localStorage.getItem(NAV_COLLAPSED_KEY)).toBe(String(expanded));
	});

	it('stored collapsed preference starts as an icon rail', () => {
		localStorage.setItem(NAV_COLLAPSED_KEY, 'true');
		renderShell();
		const toggle = screen.getByRole('button', { name: 'Expand navigation' });
		expect(toggle.getAttribute('aria-expanded')).toBe('false');
	});

	it('inspector is closed by default and shows real workspace facts', async () => {
		const { container } = renderShell();
		const panel = container.querySelector('[data-vael-part="details-inspector"]');
		expect(panel).toBeTruthy();
		expect(panel!.hasAttribute('hidden')).toBe(true);
		const toggle = screen.getByRole('button', { name: 'Toggle details panel' });
		expect(toggle.getAttribute('aria-pressed')).toBe('false');
		await fireEvent.click(toggle);
		expect(
			screen.getByRole('button', { name: 'Toggle details panel' }).getAttribute('aria-pressed')
		).toBe('true');
		expect(panel!.hasAttribute('hidden')).toBe(false);
		expect(panel!.textContent).toContain('README.md');
		expect(panel!.textContent).toContain('Ln 1, Col 1');
		await fireEvent.click(screen.getByRole('button', { name: 'Close details panel' }));
		expect(panel!.hasAttribute('hidden')).toBe(true);
	});

	it('keeps the same rail geometry on every components route', () => {
		for (const pathname of ['/components', '/components/forms', '/components/calendar']) {
			const { container } = renderShell(pathname);
			const rail = container.querySelector('[data-vael-part="primary-nav"]');
			expect(rail, pathname).toBeTruthy();
			expect(
				container.querySelector('[data-vael-part="details-inspector"]')?.hasAttribute('hidden'),
				pathname
			).toBe(true);
			cleanup();
		}
	});

	it('excludes Easter, Storybook, and Pixel from structure framing', () => {
		// Common shell geometry: no Layer 1 framing/brand-type sheet loads
		// for these three (art eligibility via ThemeArt is unchanged).
		expect(themeStructureId('spring-easter')).toBeNull();
		expect(themeStructureId('storybook')).toBeNull();
		expect(themeStructureId('pixel-chronicle')).toBeNull();
		expect(themeStructureId('winter-yuletide')).toBe('winter-yuletide');
		expect(themeStructureId('obsidian-amethyst')).toBeNull();
	});

	it('shows the layouts switcher in the top bar, not a second sidebar', () => {
		const { container } = renderShell('/layouts/overview');
		const switcher = container.querySelector('[data-vael-part="layouts-switcher"]');
		expect(switcher).toBeTruthy();
		const hrefs = [...switcher!.querySelectorAll('a')].map((a) => a.getAttribute('href'));
		expect(hrefs).toEqual(['/layouts/overview', '/layouts/explorer', '/layouts/workbench']);
		expect(screen.getByRole('link', { name: 'Explorer' }).getAttribute('aria-current')).toBeNull();
	});
});
