import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { axe } from 'vitest-axe';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AppShell from '#lib/components/app/AppShell.svelte';
import AdminRoute from '#lib/components/admin/AdminRoute.svelte';
import {
	ADMIN_STORAGE_KEY,
	DEFAULT_ADMIN_POLICIES,
	createSeedAdminState,
	filterAdminUsers,
	filterAuditEntries,
	loadAdminState,
	makeAuditEntry,
	nextAdminUserId,
	saveAdminState,
	validateAdminPolicies,
	validateInvite,
	type AdminState
} from '#lib/admin.js';
import { THEME_OPTIONS } from '#lib/theme.js';

/**
 * Admin Panel (`/admin`): a labelled local-demo surface. Users, policies,
 * and the audit log are browser-local state only — no authentication, no
 * server authorization, nothing sent anywhere.
 */

function storedState(): AdminState {
	const raw = localStorage.getItem(ADMIN_STORAGE_KEY);
	if (raw === null) throw new Error('no admin state stored');
	return JSON.parse(raw) as AdminState;
}

/** Opens a Bits select and picks an option by its visible label. */
async function pickSelectOption(triggerName: RegExp, optionName: string): Promise<void> {
	await fireEvent.click(screen.getByRole('combobox', { name: triggerName }));
	const option = await screen.findByRole('option', { name: optionName });
	await fireEvent.pointerDown(option);
	await fireEvent.pointerUp(option);
}

async function openTab(name: RegExp): Promise<void> {
	await fireEvent.click(screen.getByRole('tab', { name }));
}

describe('admin store helpers (pure)', () => {
	beforeEach(() => {
		localStorage.clear();
	});

	it('filters users by text, role, and status case-insensitively', () => {
		const users = createSeedAdminState().users;
		expect(filterAdminUsers(users, { query: 'MARA', role: 'all', status: 'all' })).toHaveLength(1);
		expect(
			filterAdminUsers(users, { query: '', role: 'Operator', status: 'all' }).map((u) => u.name)
		).toEqual(['Tomas Rell', 'Nils Ferro']);
		expect(
			filterAdminUsers(users, { query: 'example.com', role: 'all', status: 'Suspended' }).map(
				(u) => u.name
			)
		).toEqual(['Joss Merri', 'Nils Ferro']);
	});

	it('validates policies against ranges and shared theme ids', () => {
		const ids = THEME_OPTIONS.map((option) => option.value);
		expect(validateAdminPolicies({ ...DEFAULT_ADMIN_POLICIES }, ids)).toEqual([]);
		expect(
			validateAdminPolicies({ ...DEFAULT_ADMIN_POLICIES, defaultThemeId: 'no-such-theme' }, ids)
		).toContain('Default theme ID is not a shared theme preference.');
		expect(
			validateAdminPolicies({ ...DEFAULT_ADMIN_POLICIES, sessionTimeoutMinutes: 0 }, ids)
		).toContain('Session timeout must be a whole number of minutes from 1 to 1440.');
		expect(
			validateAdminPolicies({ ...DEFAULT_ADMIN_POLICIES, auditRetentionDays: 0 }, ids)
		).toContain('Audit retention must be a whole number of days from 1 to 3650.');
	});

	it('validates invites including duplicate emails', () => {
		const users = createSeedAdminState().users;
		expect(
			validateInvite({ name: 'New Person', email: 'new@example.com', role: 'Viewer' }, users)
		).toEqual([]);
		expect(validateInvite({ name: '', email: 'bad', role: 'Nope' }, users).length).toBeGreaterThan(
			0
		);
		expect(
			validateInvite({ name: 'Copy', email: 'MARA@example.com', role: 'Member' }, users)
		).toContain('That email already belongs to a demo user.');
	});

	it('persists and reloads state, and allocates the next user id', () => {
		const state = createSeedAdminState();
		state.policies.sessionTimeoutMinutes = 45;
		expect(nextAdminUserId(state.users)).toBe('user-7');
		expect(saveAdminState(state)).toBeNull();
		const loaded = loadAdminState();
		expect(loaded.error).toBeNull();
		expect(loaded.state.policies.sessionTimeoutMinutes).toBe(45);
		expect(loaded.state.users).toHaveLength(6);
	});

	it('filters audit entries by text and action', () => {
		const entries = [
			makeAuditEntry('user.invited', 'new@example.com', 'ok', new Date('2026-01-01T00:00:00Z')),
			makeAuditEntry('policies.updated', 'policies', 'ok', new Date('2026-01-02T00:00:00Z'))
		];
		expect(filterAuditEntries(entries, { query: 'new@', action: 'all' })).toHaveLength(1);
		expect(filterAuditEntries(entries, { query: '', action: 'policies.updated' })).toHaveLength(1);
		expect(filterAuditEntries(entries, { query: '', action: 'all' })).toHaveLength(2);
	});
});

describe('Admin Panel route', () => {
	beforeEach(() => {
		localStorage.clear();
		localStorage.setItem('vaelstan:sample-workspace:editor-engine:v1', 'textarea');
	});

	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
	});

	it('shows the labelled local-demo overview with health rows and quick links', async () => {
		const { container } = render(AdminRoute);
		expect(screen.getByRole('heading', { name: 'Admin Panel' })).toBeTruthy();
		expect(
			screen.getByText(/Local demo · no real authentication or server authorization/)
		).toBeTruthy();
		expect(screen.getByText('Total users')).toBeTruthy();
		expect(screen.getByText('6', { selector: 'p' })).toBeTruthy();
		for (const service of ['Theme Registry', 'Server API', 'Local Store', 'Diagnostics Dock']) {
			expect(screen.getByRole('cell', { name: service })).toBeTruthy();
		}
		expect(screen.getAllByText('Operational').length).toBeGreaterThanOrEqual(2);
		for (const link of screen.getAllByRole('link', { name: 'Open Logs' })) {
			expect(link.getAttribute('href')).toBe('/logs');
		}
		for (const link of screen.getAllByRole('link', { name: 'Open Diagnostics' })) {
			expect(link.getAttribute('href')).toBe('/diagnostics');
		}
		const results = await axe(container);
		expect(results.violations).toEqual([]);
	});

	it('filters users, changes a role inline, and toggles status', async () => {
		render(AdminRoute);
		await openTab(/Users & Roles/);

		const search = screen.getByLabelText('Search users');
		await fireEvent.input(search, { target: { value: 'inca' } });
		expect(screen.getByRole('cell', { name: 'Inca Pell' })).toBeTruthy();
		expect(screen.queryByRole('cell', { name: 'Mara Venn' })).toBeNull();
		await fireEvent.input(search, { target: { value: '' } });

		// Inline role change: Member -> Viewer for Inca Pell.
		await pickSelectOption(/Role for Inca Pell:/, 'Viewer');
		await waitFor(() => {
			expect(
				screen.getByRole('combobox', { name: /Role for Inca Pell: Viewer/ }).textContent
			).toContain('Viewer');
		});
		expect(storedState().users.find((u) => u.email === 'inca@example.com')?.role).toBe('Viewer');

		// Status toggle: suspend Mara Venn via her switch.
		const toggle = screen.getByRole('switch', { name: 'Status for Mara Venn' });
		await fireEvent.click(toggle);
		await waitFor(() => {
			expect(storedState().users.find((u) => u.email === 'mara@example.com')?.status).toBe(
				'Suspended'
			);
		});
	});

	it('invites a user through the dialog into local state', async () => {
		render(AdminRoute);
		await openTab(/Users & Roles/);

		await fireEvent.click(screen.getByRole('button', { name: 'Invite user' }));
		const dialog = await screen.findByRole('dialog');
		const scoped = within(dialog);
		await fireEvent.input(scoped.getByLabelText('Name'), { target: { value: 'Priya Nair' } });
		await fireEvent.input(scoped.getByLabelText('Email'), {
			target: { value: 'priya@example.com' }
		});
		await fireEvent.click(scoped.getByRole('button', { name: 'Invite user' }));

		await waitFor(() => expect(screen.getByRole('cell', { name: 'Priya Nair' })).toBeTruthy());
		const stored = storedState();
		expect(stored.users.find((u) => u.email === 'priya@example.com')).toMatchObject({
			name: 'Priya Nair',
			role: 'Member',
			status: 'Active'
		});
		expect(stored.audit.some((entry) => entry.action === 'user.invited')).toBe(true);
	});

	it('saves and resets policies with localStorage persistence', async () => {
		render(AdminRoute);
		await openTab(/Policies & Defaults/);

		const timeout = screen.getByLabelText('Session timeout (minutes)');
		await fireEvent.input(timeout, { target: { value: '45' } });
		await fireEvent.input(screen.getByLabelText('Audit retention (days)'), {
			target: { value: '120' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Save policies' }));
		expect(await screen.findByRole('status')).toBeTruthy();
		let stored = storedState();
		expect(stored.policies.sessionTimeoutMinutes).toBe(45);
		expect(stored.policies.auditRetentionDays).toBe(120);
		expect(stored.audit.some((entry) => entry.action === 'policies.updated')).toBe(true);

		await fireEvent.click(screen.getByRole('button', { name: 'Reset to defaults' }));
		stored = storedState();
		expect(stored.policies).toMatchObject({
			defaultThemeId: DEFAULT_ADMIN_POLICIES.defaultThemeId,
			defaultDensity: DEFAULT_ADMIN_POLICIES.defaultDensity,
			sessionTimeoutMinutes: DEFAULT_ADMIN_POLICIES.sessionTimeoutMinutes,
			auditRetentionDays: DEFAULT_ADMIN_POLICIES.auditRetentionDays
		});
		expect(stored.audit.some((entry) => entry.action === 'policies.reset')).toBe(true);
		expect((screen.getByLabelText('Session timeout (minutes)') as HTMLInputElement).value).toBe(
			String(DEFAULT_ADMIN_POLICIES.sessionTimeoutMinutes)
		);
	});

	it('records every admin action in the audit log automatically', async () => {
		render(AdminRoute);
		await openTab(/Users & Roles/);

		await pickSelectOption(/Role for Tomas Rell:/, 'Admin');
		await fireEvent.click(screen.getByRole('switch', { name: 'Status for Tomas Rell' }));

		await openTab(/Policies & Defaults/);
		await fireEvent.click(screen.getByRole('button', { name: 'Save policies' }));

		await openTab(/Audit Log/);
		expect(await screen.findByText('user.role_changed')).toBeTruthy();
		expect(screen.getByText('user.suspended')).toBeTruthy();
		expect(screen.getByText('policies.updated')).toBeTruthy();
		expect(screen.getAllByRole('cell', { name: 'tomas@example.com' }).length).toBeGreaterThan(0);
		expect(screen.getAllByText('ok').length).toBeGreaterThanOrEqual(3);

		// The audit log itself is searchable.
		await fireEvent.input(screen.getByLabelText('Search audit log'), {
			target: { value: 'policies.updated' }
		});
		expect(screen.getByText('policies.updated')).toBeTruthy();
		expect(screen.queryByText('user.role_changed')).toBeNull();
	});

	it('adds Admin to the shell rail with active state and the palette route', async () => {
		const { container } = render(AppShell, {
			props: { pathname: '/admin', mode: 'static' as const }
		});
		const rail = container.querySelector('[data-vael-part="primary-nav"]');
		expect(rail).toBeTruthy();
		const railAdmin = [...rail!.querySelectorAll('a')].find(
			(a) => a.getAttribute('aria-label') === 'Admin' && a.getAttribute('href') === '/admin'
		);
		expect(railAdmin).toBeTruthy();
		expect(railAdmin?.getAttribute('aria-current')).toBe('page');
		expect(container.querySelector('[data-vael-part="location"]')?.textContent).toContain(
			'Admin Panel'
		);

		await fireEvent.click(screen.getByRole('button', { name: 'Open command palette' }));
		const option = await screen.findByRole('option', { name: /Admin Panel/ });
		expect(option.getAttribute('href')).toBe('/admin');
	});
});
