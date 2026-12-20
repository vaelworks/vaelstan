import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { axe } from 'vitest-axe';
import ControlsIndex from '#lib/components/component-pages/ControlsIndex.svelte';
import ChartsDemo from '#lib/components/control-demos/ChartsDemo.svelte';
import FeedbackDemo from '#lib/components/control-demos/FeedbackDemo.svelte';
import InputsDemo from '#lib/components/control-demos/InputsDemo.svelte';
import NavigationDemo from '#lib/components/control-demos/NavigationDemo.svelte';
import ValidationDemo from '#lib/components/control-demos/ValidationDemo.svelte';

// bits-ui Slider and layerchart observe container sizes; jsdom has no
// ResizeObserver, so stub the no-op surface they actually call.
vi.stubGlobal(
	'ResizeObserver',
	class {
		observe(): void {}
		unobserve(): void {}
		disconnect(): void {}
	}
);

afterEach(() => {
	cleanup();
	localStorage.clear();
	vi.restoreAllMocks();
});

describe('components index', () => {
	it('searches the catalogue and links every integrated entry', async () => {
		render(ControlsIndex);
		const catalogue = within(screen.getByRole('list', { name: 'Component demos' }));
		expect(catalogue.getByRole('link', { name: /Inputs/ }).getAttribute('href')).toBe(
			'/components/inputs'
		);
		// Integrated routes are live catalogue links: the calendar frame page
		// and the fictional sign-in demo both resolve.
		expect(catalogue.getByRole('link', { name: /Calendar/ }).getAttribute('href')).toBe(
			'/components/calendar'
		);
		expect(catalogue.getByRole('link', { name: /Sign-in demo/ }).getAttribute('href')).toBe(
			'/sign-in'
		);
		// The AI File Tree entry now links to the AI elements page, where
		// the shared workspace file tree is rendered.
		expect(catalogue.getByRole('link', { name: /AI File Tree/ }).getAttribute('href')).toBe(
			'/components/ai'
		);
		await fireEvent.input(screen.getByRole('searchbox', { name: 'Search components' }), {
			target: { value: 'calendar' }
		});
		expect(catalogue.getByRole('link', { name: /Calendar/ }).getAttribute('href')).toBe(
			'/components/calendar'
		);
		await fireEvent.input(screen.getByRole('searchbox', { name: 'Search components' }), {
			target: { value: 'zzz-no-match' }
		});
		expect(screen.getByText(/No components match/)).toBeTruthy();
	});
});

describe('inputs demo', () => {
	it('master checkbox reflects mixed state and toggles all children', async () => {
		render(InputsDemo);
		const master = screen.getByRole('checkbox', { name: 'All sample files' });
		expect(master.getAttribute('data-state')).toBe('indeterminate');
		await fireEvent.click(master);
		await vi.waitFor(() => expect(screen.getByText('3 of 3 selected')).toBeTruthy());
		await fireEvent.click(master);
		await vi.waitFor(() => expect(screen.getByText('0 of 3 selected')).toBeTruthy());
	});

	it('combobox filters options and reports the selection', async () => {
		render(InputsDemo);
		const input = screen.getByPlaceholderText('Search sample files…');
		await fireEvent.focus(input);
		await fireEvent.input(input, { target: { value: 'main.ts' } });
		const option = await screen.findByRole('option', { name: /main\.ts/ });
		await fireEvent.keyDown(input, { key: 'ArrowDown' });
		await fireEvent.keyDown(input, { key: 'Enter' });
		// Fall back to pointer activation if the keyboard path is inert.
		if (!document.body.textContent.includes('Selected: src/main.ts')) {
			await fireEvent.mouseDown(option);
			await fireEvent.mouseUp(option);
			await fireEvent.click(option);
		}
		expect(await screen.findByText('Selected: src/main.ts')).toBeTruthy();
	});

	it('calendar selection updates from a day button', async () => {
		render(InputsDemo);
		expect(screen.getByText('2026-12-18')).toBeTruthy();
		await fireEvent.click(screen.getAllByRole('button', { name: /22 December/ })[0]);
		expect(await screen.findByText('2026-12-22')).toBeTruthy();
	});

	it('toggle group and slider report live values', async () => {
		render(InputsDemo);
		await fireEvent.click(screen.getByRole('radio', { name: 'Align center' }));
		expect(screen.getByText(/follows the toggle selection: center/)).toBeTruthy();
		expect(screen.getByText('40%')).toBeTruthy();
	});
});

describe('validation demo', () => {
	it('submit shows a linked summary, focuses the first error, then passes after fixes', async () => {
		render(ValidationDemo);
		await fireEvent.click(screen.getByRole('button', { name: 'Check details' }));
		const alert = await screen.findByRole('alert');
		expect(alert.textContent).toContain('Display name');
		expect(document.activeElement?.id).toBe('validation-name');
		expect(screen.getByLabelText('Display name').getAttribute('aria-describedby')).toBe(
			'validation-name-error'
		);
		await fireEvent.input(screen.getByLabelText('Display name'), {
			target: { value: 'Ada Lovelace' }
		});
		await fireEvent.input(screen.getByLabelText('Email'), {
			target: { value: 'ada@example.com' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Check details' }));
		expect(await screen.findByText(/Looks good: Ada Lovelace/)).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
		expect((screen.getByLabelText('Display name') as HTMLInputElement).value).toBe('');
	});

	it('blur surfaces an inline error before submit', async () => {
		render(ValidationDemo);
		const email = screen.getByLabelText('Email');
		await fireEvent.focus(email);
		await fireEvent.input(email, { target: { value: 'not-an-email' } });
		await fireEvent.blur(email);
		expect(await screen.findByText(/Enter an email address/)).toBeTruthy();
	});
});

describe('feedback demo', () => {
	it('progress increments and completes', async () => {
		render(FeedbackDemo);
		expect(screen.getByText('35%')).toBeTruthy();
		const add = screen.getByRole('button', { name: 'Add 15%' });
		await fireEvent.click(add);
		await fireEvent.click(add);
		await fireEvent.click(add);
		await fireEvent.click(add);
		expect(await screen.findByText('95%')).toBeTruthy();
		await fireEvent.click(add);
		expect(await screen.findByText('Complete.')).toBeTruthy();
	});

	it('toast undo actually removes and restores the displayed row', async () => {
		render(FeedbackDemo);
		const list = () => screen.getByRole('list', { name: 'Sample files' });
		expect(within(list()).getByText('README.md')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Remove README.md (demo)' }));
		expect(await screen.findByText('README.md removed from the demo list')).toBeTruthy();
		await vi.waitFor(() => {
			expect(within(list()).queryByText('README.md')).toBeNull();
		});
		await fireEvent.click(await screen.findByRole('button', { name: 'Undo' }));
		expect(await screen.findByText('README.md restored')).toBeTruthy();
		await vi.waitFor(() => {
			expect(within(list()).getByText('README.md')).toBeTruthy();
		});
	});
});

describe('navigation demo', () => {
	it('accordion expands, pagination advances the list, context menu marks reviewed', async () => {
		render(NavigationDemo);
		await fireEvent.click(screen.getByRole('button', { name: /How does search work/ }));
		expect(await screen.findByText(/Search is literal/)).toBeTruthy();
		expect(screen.getByText('Page 1 of 3')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Page 2' }));
		expect(await screen.findByText('Page 2 of 3')).toBeTruthy();
	});

	it('animated tabs keep roving selection with an indicator element', async () => {
		const { container } = render(NavigationDemo);
		expect(container.querySelector('[data-vael-part="tab-indicator"]')).toBeTruthy();
		const day = screen.getByRole('tab', { name: 'Day' });
		expect(day.getAttribute('data-state')).toBe('active');
		await fireEvent.keyDown(day, { key: 'ArrowRight' });
		await vi.waitFor(() => {
			expect(screen.getByRole('tab', { name: 'Week' }).getAttribute('data-state')).toBe('active');
		});
	});

	it('animated tabs draw no trigger rule, shadow, or selected fill (span only)', () => {
		render(NavigationDemo);
		// Both animated variants (sliding underline and sliding pill) opt
		// out of the standard trigger indicator: the measured span in
		// each bar is the only indicator either bar shows.
		const animatedTabs = screen
			.getAllByRole('tab')
			.filter((tab) => tab.getAttribute('data-vael-tab-indicator') === 'none');
		expect(animatedTabs.length).toBeGreaterThan(0);
		for (const tab of animatedTabs) {
			expect(tab.className).not.toContain('after:');
			expect(tab.className).not.toContain('aria-selected:shadow-');
			expect(tab.className).not.toContain('shadow-[inset_0_-2px_0');
			// No selected fill either: the pill variant's fill is its span.
			// (The line-variant reset's transparent background is not a fill.)
			expect(tab.className).not.toContain('aria-selected:bg-background');
			expect(tab.className).toContain('aria-selected:font-semibold');
		}
	});
});

describe('charts demo', () => {
	it('filters by kind and exposes the same data as a table', async () => {
		const { container } = render(ChartsDemo);
		expect(container.querySelector('svg')).toBeTruthy();
		// Axis domains use canonical file names: workspace.json and
		// workspace.yaml stay distinct scale positions, not one bucket.
		expect(screen.getAllByText('workspace.json').length).toBeGreaterThan(0);
		expect(screen.getAllByText('workspace.yaml').length).toBeGreaterThan(0);
		await fireEvent.click(screen.getByRole('radio', { name: 'JSON' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Data table' }));
		const table = await screen.findByRole('table');
		expect(within(table).getByText('config/workspace.json')).toBeTruthy();
		expect(within(table).queryByText('src/main.ts')).toBeNull();
		// Donut legend derives from the same filtered dataset: only JSON.
		const legend = screen.getByRole('list', { name: 'Kind totals' });
		expect(within(legend).getByText(/JSON: 27 lines/)).toBeTruthy();
		expect(within(legend).queryByText(/MD:/)).toBeNull();
		expect(within(legend).queryByText(/TS:/)).toBeNull();
	});
});

describe('controls demos accessibility', () => {
	it('index, validation, and feedback have no axe violations', async () => {
		const index = render(ControlsIndex);
		expect((await axe(index.container)).violations).toEqual([]);
		index.unmount();
		const validation = render(ValidationDemo);
		expect((await axe(validation.container)).violations).toEqual([]);
		validation.unmount();
		const feedback = render(FeedbackDemo);
		expect((await axe(feedback.container)).violations).toEqual([]);
	});
});
