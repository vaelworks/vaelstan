/**
 * Browser-local admin panel state for the Vaelstan reference app.
 *
 * This is a labelled local demo only: there is no real authentication and
 * no server authorization. Users, policies, and the audit log live in this
 * browser under one dedicated key, are validated on load, and nothing is
 * sent to a server. Changing a role, toggling a status, inviting a user,
 * or saving policies records an audit entry in the same state object, so
 * the audit log always matches the persisted demo state.
 */

/** The one localStorage key the admin panel owns. */
export const ADMIN_STORAGE_KEY = 'vaelstan:admin:v1';

/** Actor recorded for every demo audit entry. */
export const ADMIN_ACTOR = 'Local admin (demo)';

/** Roles a demo user can hold. */
export type AdminRole = 'Admin' | 'Operator' | 'Member' | 'Viewer';

/** All demo roles, in display order. */
export const ADMIN_ROLES: readonly AdminRole[] = ['Admin', 'Operator', 'Member', 'Viewer'];

/** Lifecycle status of a demo user. */
export type AdminUserStatus = 'Active' | 'Suspended';

/** All demo user statuses. */
export const ADMIN_USER_STATUSES: readonly AdminUserStatus[] = ['Active', 'Suspended'];

/** One demo user in the Users & Roles table. */
export interface AdminUser {
	/** Stable local id (`user-<n>` for seeds and invites). */
	id: string;
	/** Display name. */
	name: string;
	/** Email address (unique within the demo set, case-insensitive). */
	email: string;
	/** Current role. */
	role: AdminRole;
	/** Current status. */
	status: AdminUserStatus;
}

/** Default density for new local profiles. */
export type AdminDefaultDensity = 'comfortable' | 'compact';

/** Editable application defaults shown on the Policies & Defaults tab. */
export interface AdminPolicies {
	/** Default theme preference id (`system` or a shared theme id). */
	defaultThemeId: string;
	/** Default density for new local profiles. */
	defaultDensity: AdminDefaultDensity;
	/** Whether expressive themes are allowed by default. */
	allowExpressiveThemes: boolean;
	/** Local session timeout in minutes (demo value only). */
	sessionTimeoutMinutes: number;
	/** Audit retention window in days (demo value only). */
	auditRetentionDays: number;
}

/** Factory defaults for a fresh browser profile. */
export const DEFAULT_ADMIN_POLICIES: AdminPolicies = {
	defaultThemeId: 'system',
	defaultDensity: 'comfortable',
	allowExpressiveThemes: true,
	sessionTimeoutMinutes: 30,
	auditRetentionDays: 90
};

/** One chronological audit entry for an admin action. */
export interface AdminAuditEntry {
	/** Stable local id. */
	id: string;
	/** ISO timestamp of the action. */
	timestamp: string;
	/** Who performed the action (always the local demo actor). */
	actor: string;
	/** Closed action code, e.g. `user.invited` or `policies.updated`. */
	action: string;
	/** What the action targeted (a user email, or `policies`). */
	target: string;
	/** Closed outcome code, usually `ok`. */
	outcome: string;
}

/** The full persisted admin demo state. */
export interface AdminState {
	users: AdminUser[];
	policies: AdminPolicies;
	audit: AdminAuditEntry[];
}

/** Seed users for a fresh browser profile (fictional demo accounts). */
export const SEED_ADMIN_USERS: readonly AdminUser[] = [
	{ id: 'user-1', name: 'Mara Venn', email: 'mara@example.com', role: 'Admin', status: 'Active' },
	{
		id: 'user-2',
		name: 'Tomas Rell',
		email: 'tomas@example.com',
		role: 'Operator',
		status: 'Active'
	},
	{ id: 'user-3', name: 'Inca Pell', email: 'inca@example.com', role: 'Member', status: 'Active' },
	{
		id: 'user-4',
		name: 'Joss Merri',
		email: 'joss@example.com',
		role: 'Member',
		status: 'Suspended'
	},
	{ id: 'user-5', name: 'Ada Birch', email: 'ada@example.com', role: 'Viewer', status: 'Active' },
	{
		id: 'user-6',
		name: 'Nils Ferro',
		email: 'nils@example.com',
		role: 'Operator',
		status: 'Suspended'
	}
];

/** The storage surface persistence needs (real `localStorage` or a double). */
export interface AdminStorage {
	getItem(key: string): string | null;
	setItem(key: string, value: string): void;
}

function defaultStorage(): AdminStorage | null {
	try {
		return typeof localStorage === 'undefined' ? null : localStorage;
	} catch {
		return null;
	}
}

/** A fresh seed state (deep copies, so callers can mutate freely). */
export function createSeedAdminState(): AdminState {
	return {
		users: SEED_ADMIN_USERS.map((user) => ({ ...user })),
		policies: { ...DEFAULT_ADMIN_POLICIES },
		audit: []
	};
}

/** True when the value is one of the demo roles. */
export function isAdminRole(value: unknown): value is AdminRole {
	return typeof value === 'string' && (ADMIN_ROLES as readonly string[]).includes(value);
}

/** True when the value is one of the demo statuses. */
export function isAdminUserStatus(value: unknown): value is AdminUserStatus {
	return typeof value === 'string' && (ADMIN_USER_STATUSES as readonly string[]).includes(value);
}

function isRecord(value: unknown): value is Record<string, unknown> {
	return value !== null && typeof value === 'object' && !Array.isArray(value);
}

/** Coerce one persisted user, or return null when it is not usable. */
function coerceUser(value: unknown): AdminUser | null {
	if (!isRecord(value)) return null;
	if (typeof value.id !== 'string' || value.id === '') return null;
	if (typeof value.name !== 'string' || value.name.trim() === '') return null;
	if (typeof value.email !== 'string' || value.email.trim() === '') return null;
	if (!isAdminRole(value.role)) return null;
	if (!isAdminUserStatus(value.status)) return null;
	return {
		id: value.id,
		name: value.name,
		email: value.email,
		role: value.role,
		status: value.status
	};
}

/** Coerce one persisted audit entry, or return null when it is not usable. */
function coerceAuditEntry(value: unknown): AdminAuditEntry | null {
	if (!isRecord(value)) return null;
	if (typeof value.id !== 'string' || value.id === '') return null;
	if (typeof value.timestamp !== 'string' || value.timestamp === '') return null;
	if (typeof value.actor !== 'string') return null;
	if (typeof value.action !== 'string' || value.action === '') return null;
	if (typeof value.target !== 'string') return null;
	if (typeof value.outcome !== 'string') return null;
	return {
		id: value.id,
		timestamp: value.timestamp,
		actor: value.actor,
		action: value.action,
		target: value.target,
		outcome: value.outcome
	};
}

/** Coerce persisted policies onto the defaults, field by field. */
export function coerceAdminPolicies(value: unknown): AdminPolicies {
	if (!isRecord(value)) return { ...DEFAULT_ADMIN_POLICIES };
	const density =
		value.defaultDensity === 'comfortable' || value.defaultDensity === 'compact'
			? value.defaultDensity
			: DEFAULT_ADMIN_POLICIES.defaultDensity;
	const timeout =
		typeof value.sessionTimeoutMinutes === 'number' && Number.isFinite(value.sessionTimeoutMinutes)
			? value.sessionTimeoutMinutes
			: DEFAULT_ADMIN_POLICIES.sessionTimeoutMinutes;
	const retention =
		typeof value.auditRetentionDays === 'number' && Number.isFinite(value.auditRetentionDays)
			? value.auditRetentionDays
			: DEFAULT_ADMIN_POLICIES.auditRetentionDays;
	return {
		defaultThemeId:
			typeof value.defaultThemeId === 'string' && value.defaultThemeId.trim() !== ''
				? value.defaultThemeId
				: DEFAULT_ADMIN_POLICIES.defaultThemeId,
		defaultDensity: density,
		allowExpressiveThemes:
			typeof value.allowExpressiveThemes === 'boolean'
				? value.allowExpressiveThemes
				: DEFAULT_ADMIN_POLICIES.allowExpressiveThemes,
		sessionTimeoutMinutes: timeout,
		auditRetentionDays: retention
	};
}

export interface LoadAdminStateResult {
	/** Stored state, or the seed state when nothing valid is stored. */
	state: AdminState;
	/** Human-readable problem when storage held unreadable/invalid data. */
	error: string | null;
}

/** Load the saved admin state, falling back to the seed state. Never throws. */
export function loadAdminState(
	storage: AdminStorage | null = defaultStorage()
): LoadAdminStateResult {
	if (storage === null) return { state: createSeedAdminState(), error: null };
	let raw: string | null;
	try {
		raw = storage.getItem(ADMIN_STORAGE_KEY);
	} catch {
		return {
			state: createSeedAdminState(),
			error: 'Admin panel state could not be read in this browser; showing demo defaults.'
		};
	}
	if (raw === null) return { state: createSeedAdminState(), error: null };
	try {
		const parsed: unknown = JSON.parse(raw);
		if (!isRecord(parsed)) {
			return {
				state: createSeedAdminState(),
				error: 'Admin panel state in this browser is invalid; showing demo defaults.'
			};
		}
		const users = Array.isArray(parsed.users)
			? parsed.users.flatMap((entry) => {
					const user = coerceUser(entry);
					return user === null ? [] : [user];
				})
			: [];
		const audit = Array.isArray(parsed.audit)
			? parsed.audit.flatMap((entry) => {
					const auditEntry = coerceAuditEntry(entry);
					return auditEntry === null ? [] : [auditEntry];
				})
			: [];
		return {
			state: {
				users: users.length > 0 ? users : createSeedAdminState().users,
				policies: coerceAdminPolicies(parsed.policies),
				audit
			},
			error: null
		};
	} catch {
		return {
			state: createSeedAdminState(),
			error: 'Admin panel state could not be read in this browser; showing demo defaults.'
		};
	}
}

/** Persist admin state. Returns null on success, else an error message. */
export function saveAdminState(
	state: AdminState,
	storage: AdminStorage | null = defaultStorage()
): string | null {
	if (storage === null)
		return 'Admin panel state could not be saved: browser storage is unavailable.';
	try {
		storage.setItem(ADMIN_STORAGE_KEY, JSON.stringify(state));
		return null;
	} catch {
		return 'Admin panel state could not be saved in this browser; this tab keeps the changes.';
	}
}

/**
 * Validate policies. `validThemeIds` (the shared theme preference ids,
 * including `system`) rejects an unknown default theme when supplied.
 */
export function validateAdminPolicies(
	policies: AdminPolicies,
	validThemeIds?: readonly string[]
): string[] {
	const errors: string[] = [];
	if (policies.defaultThemeId.trim() === '') {
		errors.push('Give a default theme ID.');
	} else if (validThemeIds !== undefined && !validThemeIds.includes(policies.defaultThemeId)) {
		errors.push('Default theme ID is not a shared theme preference.');
	}
	if (policies.defaultDensity !== 'comfortable' && policies.defaultDensity !== 'compact') {
		errors.push('Choose a default density.');
	}
	if (
		!Number.isInteger(policies.sessionTimeoutMinutes) ||
		policies.sessionTimeoutMinutes < 1 ||
		policies.sessionTimeoutMinutes > 1440
	) {
		errors.push('Session timeout must be a whole number of minutes from 1 to 1440.');
	}
	if (
		!Number.isInteger(policies.auditRetentionDays) ||
		policies.auditRetentionDays < 1 ||
		policies.auditRetentionDays > 3650
	) {
		errors.push('Audit retention must be a whole number of days from 1 to 3650.');
	}
	return errors;
}

/** Validate an invite against the current demo users. */
export function validateInvite(
	input: { name: string; email: string; role: string },
	existing: readonly AdminUser[]
): string[] {
	const errors: string[] = [];
	if (input.name.trim() === '') errors.push('Give the user a name.');
	const email = input.email.trim();
	if (email === '') {
		errors.push('Give the user an email address.');
	} else if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
		errors.push('Enter a valid email address.');
	} else if (existing.some((user) => user.email.toLowerCase() === email.toLowerCase())) {
		errors.push('That email already belongs to a demo user.');
	}
	if (!isAdminRole(input.role)) errors.push('Choose a role.');
	return errors;
}

/** Next stable local user id after the current set. */
export function nextAdminUserId(users: readonly AdminUser[]): string {
	let max = 0;
	for (const user of users) {
		const match = /^user-(\d+)$/.exec(user.id);
		if (match !== null) max = Math.max(max, Number(match[1]));
	}
	return `user-${max + 1}`;
}

let auditCounter = 0;

/** Build one audit entry for an admin action. */
export function makeAuditEntry(
	action: string,
	target: string,
	outcome = 'ok',
	now: Date = new Date()
): AdminAuditEntry {
	auditCounter += 1;
	return {
		id: `audit-${now.getTime()}-${auditCounter}`,
		timestamp: now.toISOString(),
		actor: ADMIN_ACTOR,
		action,
		target,
		outcome
	};
}

/** Append an audit entry (new entries sort last chronologically). */
export function appendAuditEntry(state: AdminState, entry: AdminAuditEntry): AdminState {
	return { ...state, audit: [...state.audit, entry] };
}

/** Filter users by free text plus optional role and status. */
export function filterAdminUsers(
	users: readonly AdminUser[],
	filter: { query: string; role: string; status: string }
): AdminUser[] {
	const query = filter.query.trim().toLowerCase();
	return users.filter((user) => {
		if (filter.role !== 'all' && user.role !== filter.role) return false;
		if (filter.status !== 'all' && user.status !== filter.status) return false;
		if (query === '') return true;
		return user.name.toLowerCase().includes(query) || user.email.toLowerCase().includes(query);
	});
}

/** Filter audit entries by free text plus an optional exact action. */
export function filterAuditEntries(
	entries: readonly AdminAuditEntry[],
	filter: { query: string; action: string }
): AdminAuditEntry[] {
	const query = filter.query.trim().toLowerCase();
	return entries.filter((entry) => {
		if (filter.action !== 'all' && entry.action !== filter.action) return false;
		if (query === '') return true;
		return [entry.actor, entry.action, entry.target, entry.outcome]
			.join(' ')
			.toLowerCase()
			.includes(query);
	});
}

/** Distinct audit actions present in the log, in first-seen order. */
export function auditActions(entries: readonly AdminAuditEntry[]): string[] {
	const seen: string[] = [];
	for (const entry of entries) {
		if (!seen.includes(entry.action)) seen.push(entry.action);
	}
	return seen;
}
