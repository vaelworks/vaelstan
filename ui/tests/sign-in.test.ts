import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SignInRoute from '#lib/components/sign-in/SignInRoute.svelte';
import { DEMO_ACCOUNTS, demoAccountById } from '#lib/components/sign-in/demo-accounts.js';
import { AVATAR_PORTRAITS, avatarById } from '#lib/account/avatars.js';

/** Render the demo with a near-instant simulated sign-in pause. */
function renderSignIn(simulateDelayMs = 5) {
	return render(SignInRoute, { props: { simulateDelayMs } });
}

/**
 * Activate a button the way a keyboard does: keydown (recorded by the
 * button itself), the resulting click, then the keyup release.
 */
async function keyboardActivate(button: HTMLElement, key = 'Enter'): Promise<void> {
	button.focus();
	await fireEvent.keyDown(button, { key });
	await fireEvent.click(button);
	await fireEvent.keyUp(button, { key });
}

/** Resolve after `count` animation frames have had a chance to run. */
async function animationFrames(count: number): Promise<void> {
	for (let index = 0; index < count; index += 1) {
		await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
	}
}

function storedFingerprints(): string {
	let stored = '';
	for (let index = 0; index < localStorage.length; index += 1) {
		const key = localStorage.key(index);
		if (key !== null) stored += `${key}=${localStorage.getItem(key) ?? ''};`;
	}
	for (let index = 0; index < sessionStorage.length; index += 1) {
		const key = sessionStorage.key(index);
		if (key !== null) stored += `session:${key}=${sessionStorage.getItem(key) ?? ''};`;
	}
	return stored;
}

describe('fictional demo accounts', () => {
	it('uses only existing party portraits, with exactly one unavailable account', () => {
		// Every choice offered on the page must resolve against the current
		// 28-portrait catalog: DEMO_ACCOUNTS drops unresolved ids, so pinning
		// the exact ids (not just a minimum count) fails if a portrait
		// retires out from under the demo.
		expect(AVATAR_PORTRAITS).toHaveLength(28);
		expect(DEMO_ACCOUNTS.map((account) => account.id)).toEqual([
			'mara-venn',
			'tomas-rell',
			'inca-pell',
			'joss-merri'
		]);
		expect(DEMO_ACCOUNTS.map((account) => account.portrait.id)).toEqual([
			'party-sky-pirate',
			'party-warrior',
			'party-bard',
			'party-goblin'
		]);
		for (const account of DEMO_ACCOUNTS) {
			expect(avatarById(account.portrait.id)?.src).toBe(account.portrait.src);
			expect(account.portrait.id).toMatch(/^party-/);
			expect(account.portrait.src).toMatch(/^\/avatars-party-v1\/party-[a-z-]+\.webp$/);
			// Fictional names and desks only: no contact details anywhere.
			expect(account.name).not.toContain('@');
			expect(account.detail).not.toContain('@');
			expect(demoAccountById(account.id)).toBe(account);
		}
		expect(DEMO_ACCOUNTS.filter((account) => !account.available)).toHaveLength(1);
		expect(demoAccountById('no-such-account')).toBeUndefined();
	});
});

describe('local fictional sign-in demo', () => {
	beforeEach(() => {
		localStorage.clear();
		sessionStorage.clear();
	});

	afterEach(() => {
		cleanup();
		localStorage.clear();
		sessionStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('labels the page as a fictional demo and offers accounts with no preselection', () => {
		const { container } = renderSignIn();
		expect(screen.getAllByText('Local fictional demo').length).toBeGreaterThanOrEqual(1);
		expect(screen.getByRole('heading', { name: 'Sign in', level: 1 })).toBeTruthy();
		expect(screen.getByText('Vaelstan')).toBeTruthy();

		// Predefined accounts only: no password, email, token, or free-text
		// inputs of any kind.
		expect(container.querySelectorAll('input, textarea, select')).toHaveLength(0);

		const radios = screen.getAllByRole('radio');
		expect(radios).toHaveLength(DEMO_ACCOUNTS.length);
		for (const radio of radios) {
			expect(radio.getAttribute('aria-checked')).toBe('false');
		}
		expect(screen.getByText('No account is selected yet.')).toBeTruthy();

		// Every option is pictured with an illustrated party portrait,
		// never a legacy catalog avatar.
		for (const account of DEMO_ACCOUNTS) {
			const radio = screen.getByRole('radio', { name: account.name });
			const row = radio.closest('div') as HTMLElement;
			const image = row.querySelector('img');
			expect(image?.getAttribute('src')).toBe(account.portrait.src);
			expect(image?.getAttribute('src')).not.toMatch(/avatars-astra-v1|avatars\//);
		}

		// Each radio keeps its concise name and associates its visible
		// description through a unique aria-describedby — including the
		// unavailable account, whose description says so.
		const descriptionIds = new Set<string>();
		for (const account of DEMO_ACCOUNTS) {
			const radio = screen.getByRole('radio', { name: account.name });
			expect(radio.getAttribute('aria-label')).toBe(account.name);
			const describedBy = radio.getAttribute('aria-describedby');
			expect(describedBy).toBe(`sign-in-account-${account.id}-description`);
			expect(descriptionIds.has(describedBy as string)).toBe(false);
			descriptionIds.add(describedBy as string);
			expect(document.getElementById(describedBy as string)?.textContent?.trim()).toBe(
				account.detail
			);
		}
		const unavailable = DEMO_ACCOUNTS.find((account) => !account.available);
		expect(unavailable).toBeTruthy();
		const unavailableRadio = screen.getByRole('radio', { name: unavailable?.name as string });
		const unavailableDescription = document.getElementById(
			unavailableRadio.getAttribute('aria-describedby') as string
		);
		expect(unavailableDescription?.textContent).toContain('unavailable');
	});

	it('reports a missing selection accessibly and moves focus to the accounts', async () => {
		renderSignIn();
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

		expect(screen.getByText('Choose a fictional account first.')).toBeTruthy();
		const group = screen.getByRole('radiogroup', { name: /Fictional account/ });
		expect(group.getAttribute('aria-describedby')).toBe('sign-in-error');
		expect(document.getElementById('sign-in-error')?.textContent).toContain(
			'Choose a fictional account first.'
		);
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
		});
	});

	it('moves between accounts with the keyboard and selects with Space', async () => {
		renderSignIn();
		const first = screen.getByRole('radio', { name: 'Mara Venn' });
		first.focus();
		await fireEvent.keyDown(first, { key: 'ArrowDown' });
		const second = screen.getByRole('radio', { name: 'Tomas Rell' });
		// The shared radio primitive roves focus with the arrow keys;
		// Space is what commits the focused account (Enter clicks too).
		expect(document.activeElement).toBe(second);
		await fireEvent.keyDown(second, { key: ' ' });
		await vi.waitFor(() => {
			expect(second.getAttribute('aria-checked')).toBe('true');
		});
	});

	it('never steals later Enter/Space after a pointer submission', async () => {
		renderSignIn();
		const submit = screen.getByRole('button', { name: 'Sign in' });
		await fireEvent.click(submit);
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
		});

		// The visitor moves on with the keyboard: focus another account,
		// arrow within the group, release keys on window and elsewhere.
		// None of it may be redirected back to the first account.
		const inca = screen.getByRole('radio', { name: 'Inca Pell' });
		inca.focus();
		await fireEvent.keyUp(window, { key: 'Enter' });
		await fireEvent.keyUp(submit, { key: 'Enter' });
		await fireEvent.keyUp(inca, { key: ' ' });
		await fireEvent.keyDown(inca, { key: 'ArrowDown' });
		await fireEvent.keyUp(window, { key: 'ArrowDown' });
		await animationFrames(2);
		expect(document.activeElement?.id).toBe('sign-in-account-joss-merri');
	});

	it('scopes the keyup correction to the originating keyboard activation', async () => {
		renderSignIn();
		const submit = screen.getByRole('button', { name: 'Sign in' });
		await keyboardActivate(submit, 'Enter');

		expect(screen.getByText('Choose a fictional account first.')).toBeTruthy();
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
		});

		// The scoped correction fired once on the button's own keyup; a
		// later Enter elsewhere is the visitor's, not a correction.
		const tomas = screen.getByRole('radio', { name: 'Tomas Rell' });
		tomas.focus();
		await fireEvent.keyUp(window, { key: 'Enter' });
		await fireEvent.keyUp(submit, { key: 'Enter' });
		await animationFrames(2);
		expect(document.activeElement).toBe(tomas);
	});

	it('handles repeated validation without stacking stale corrections', async () => {
		renderSignIn();
		const submit = screen.getByRole('button', { name: 'Sign in' });
		for (let attempt = 0; attempt < 3; attempt += 1) {
			await keyboardActivate(submit, 'Enter');
			expect(screen.getByText('Choose a fictional account first.')).toBeTruthy();
			await vi.waitFor(() => {
				expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
			});
		}
		await fireEvent.click(submit);
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
		});

		const inca = screen.getByRole('radio', { name: 'Inca Pell' });
		inca.focus();
		await fireEvent.keyUp(window, { key: 'Enter' });
		await animationFrames(2);
		expect(document.activeElement).toBe(inca);
	});

	it('cancels pending focus work on unmount so a remount is never stolen', async () => {
		const { unmount } = renderSignIn();
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		// Validation scheduled frame-based corrections; unmount before
		// they run, then mount a fresh page with the same element ids.
		unmount();
		renderSignIn();
		await animationFrames(3);
		await fireEvent.keyUp(window, { key: 'Enter' });
		await animationFrames(2);

		expect(screen.getByText('No account is selected yet.')).toBeTruthy();
		for (const radio of screen.getAllByRole('radio')) {
			expect(radio.getAttribute('aria-checked')).toBe('false');
			expect(document.activeElement).not.toBe(radio);
		}
	});

	it('recovers from the unavailable account entirely by keyboard', async () => {
		renderSignIn();
		const mara = screen.getByRole('radio', { name: 'Mara Venn' });
		const joss = screen.getByRole('radio', { name: 'Joss Merri' });
		mara.focus();
		await fireEvent.keyDown(mara, { key: 'ArrowDown' });
		await fireEvent.keyDown(screen.getByRole('radio', { name: 'Tomas Rell' }), {
			key: 'ArrowDown'
		});
		await fireEvent.keyDown(screen.getByRole('radio', { name: 'Inca Pell' }), {
			key: 'ArrowDown'
		});
		expect(document.activeElement).toBe(joss);
		await fireEvent.keyDown(joss, { key: ' ' });
		expect(joss.getAttribute('aria-checked')).toBe('true');

		const submit = screen.getByRole('button', { name: 'Sign in' });
		await keyboardActivate(submit, 'Enter');
		expect(await screen.findByText(/Joss Merri is away in this demo/)).toBeTruthy();
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-joss-merri');
		});

		// Arrow on to the next account (wrapping), select with Space,
		// submit with the keyboard: success lands with focus on its
		// heading, and the earlier error is gone.
		await fireEvent.keyDown(joss, { key: 'ArrowDown' });
		expect(document.activeElement).toBe(mara);
		await fireEvent.keyDown(mara, { key: ' ' });
		expect(mara.getAttribute('aria-checked')).toBe('true');
		expect(screen.queryByText(/Joss Merri is away/)).toBeNull();

		await keyboardActivate(submit, 'Enter');
		const heading = await screen.findByRole('heading', {
			name: 'You are signed in as Mara Venn'
		});
		await vi.waitFor(() => {
			expect(document.activeElement).toBe(heading);
		});

		// Choosing a different account by keyboard scopes its correction
		// the same way: lands on the first account, steals nothing after.
		const again = screen.getByRole('button', { name: /Choose a different account/ });
		await keyboardActivate(again, ' ');
		expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
		await vi.waitFor(() => {
			expect(document.activeElement?.id).toBe('sign-in-account-mara-venn');
		});
		const tomas = screen.getByRole('radio', { name: 'Tomas Rell' });
		tomas.focus();
		await fireEvent.keyUp(window, { key: 'Enter' });
		await animationFrames(2);
		expect(document.activeElement).toBe(tomas);
	});

	it('simulates loading, then succeeds without storage, requests, or profile changes', async () => {
		const fetchFn = vi.fn(async () => {
			throw new Error('sign-in demo must not fetch');
		});
		vi.stubGlobal('fetch', fetchFn);
		localStorage.setItem('vaelstan:sample-workspace:personal-settings:v1', 'sentinel');
		const before = storedFingerprints();

		const { container } = renderSignIn(30);
		await fireEvent.click(screen.getByRole('radio', { name: 'Mara Venn' }));
		expect(screen.getByRole('radio', { name: 'Mara Venn' }).getAttribute('aria-checked')).toBe(
			'true'
		);

		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		// The loading state is visibly simulated and blocks re-entry.
		const loadingButton = screen.getByRole('button', { name: /Simulating sign-in/ });
		expect((loadingButton as HTMLButtonElement).disabled).toBe(true);
		expect(screen.getByText(/Simulating sign-in for Mara Venn/)).toBeTruthy();
		expect(container.querySelector('form')?.getAttribute('aria-busy')).toBe('true');

		const heading = await screen.findByRole('heading', {
			name: 'You are signed in as Mara Venn'
		});
		await vi.waitFor(() => {
			expect(document.activeElement).toBe(heading);
		});
		// The success view carries the demo label again.
		expect(screen.getAllByText('Local fictional demo').length).toBeGreaterThanOrEqual(1);
		expect(screen.getByText(/Nothing was sent or stored/)).toBeTruthy();
		expect(
			screen.getByText(/local profile, workspace files, and permissions did not change/)
		).toBeTruthy();

		const workspaceLink = screen.getByRole('link', { name: /Return to workspace/ });
		expect(workspaceLink.getAttribute('href')).toBe('/');

		// No choice or session is stored, and nothing was fetched.
		expect(storedFingerprints()).toBe(before);
		expect(fetchFn).not.toHaveBeenCalled();
	});

	it('fails recoverably for the unavailable fictional account', async () => {
		renderSignIn();
		const unavailable = DEMO_ACCOUNTS.find((account) => !account.available);
		expect(unavailable).toBeTruthy();

		await fireEvent.click(screen.getByRole('radio', { name: unavailable?.name as string }));
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));

		expect(
			await screen.findByText(new RegExp(`${unavailable?.name} is away in this demo`))
		).toBeTruthy();
		expect(screen.getByText(/Choose another account and try again/)).toBeTruthy();
		// Recoverable: the form and its selection are still there to change.
		expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
		expect(
			screen.getByRole('radio', { name: unavailable?.name as string }).getAttribute('aria-checked')
		).toBe('true');

		await fireEvent.click(screen.getByRole('radio', { name: 'Inca Pell' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		expect(
			await screen.findByRole('heading', { name: 'You are signed in as Inca Pell' })
		).toBeTruthy();
	});

	it('returns to an unselected form from success and on remount', async () => {
		const { unmount } = renderSignIn();
		await fireEvent.click(screen.getByRole('radio', { name: 'Tomas Rell' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		expect(
			await screen.findByRole('heading', { name: 'You are signed in as Tomas Rell' })
		).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: /Choose a different account/ }));
		expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy();
		for (const radio of screen.getAllByRole('radio')) {
			expect(radio.getAttribute('aria-checked')).toBe('false');
		}
		expect(screen.getByText('No account is selected yet.')).toBeTruthy();

		// Reload/deep-link behaviour: a fresh mount starts unselected and
		// stores nothing about the earlier choice.
		unmount();
		renderSignIn();
		expect(screen.getByText('No account is selected yet.')).toBeTruthy();
		expect(storedFingerprints()).toBe('');
	});

	it('has no axe violations in the form or success views', async () => {
		const { container } = renderSignIn();
		const results = await axe(container);
		expect(results.violations).toEqual([]);

		await fireEvent.click(screen.getByRole('radio', { name: 'Mara Venn' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
		await screen.findByRole('heading', { name: 'You are signed in as Mara Venn' });
		const success = container.querySelector('[data-vael-part="sign-in-success"]') as HTMLElement;
		expect(within(success).getByText('Local fictional demo')).toBeTruthy();
		const successResults = await axe(container);
		expect(successResults.violations).toEqual([]);
	});
});
