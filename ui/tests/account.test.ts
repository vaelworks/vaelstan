import { existsSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
	AVATAR_PORTRAITS,
	LEGACY_AVATAR_ID_ALIASES,
	RETIRED_AVATAR_SUCCESSORS,
	assignedAvatar,
	avatarById,
	canonicalAvatarId,
	isAvatarId,
	resolveAvatar,
	stableHash
} from '#lib/account/avatars.js';
import {
	PERSONAL_SETTINGS_STORAGE_KEY,
	applyPersonalSettings,
	defaultPersonalSettings,
	loadPersonalSettings,
	persistPersonalSettings,
	sanitizeDisplayName,
	sanitizePersonalSettings
} from '#lib/account/settings.js';

/** Pixel dimensions parsed from a WebP file header (VP8 or VP8X chunks). */
function webpDimensions(bytes: Buffer): { width: number; height: number } {
	expect(bytes.subarray(0, 4).toString('ascii')).toBe('RIFF');
	expect(bytes.subarray(8, 12).toString('ascii')).toBe('WEBP');
	const chunk = bytes.subarray(12, 16).toString('ascii');
	if (chunk === 'VP8X') {
		return { width: 1 + bytes.readUIntLE(24, 3), height: 1 + bytes.readUIntLE(27, 3) };
	}
	if (chunk === 'VP8 ') {
		return {
			width: bytes.readUInt16LE(26) & 0x3fff,
			height: bytes.readUInt16LE(28) & 0x3fff
		};
	}
	throw new Error(`unexpected WebP chunk ${chunk}`);
}

/** Party portrait ids appended after the v2 catalog, in sheet reading order. */
const PARTY_IDS = [
	'party-airship-engineer',
	'party-black-mage',
	'party-red-mage',
	'party-healer',
	'party-warrior',
	'party-ninja',
	'party-bard',
	'party-kitsune',
	'party-sprout-blob',
	'party-gnome',
	'party-clockwork-gnome',
	'party-stone-golem',
	'party-fae',
	'party-goblin',
	'party-demolition-expert',
	'party-spark-artificer',
	'party-dragon-torch-tinkerer',
	'party-workshop-robot',
	'party-sky-pirate'
];

/** Party portrait display names in the same order as {@link PARTY_IDS}. */
const PARTY_NAMES = [
	'Airship Engineer',
	'Black Mage',
	'Red Mage',
	'Healer',
	'Warrior',
	'Ninja',
	'Bard',
	'Kitsune',
	'Sprout Blob',
	'Gnome',
	'Clockwork Gnome',
	'Stone Golem',
	'Fae',
	'Coin Merchant',
	'Demolition Expert',
	'Spark Artificer',
	'Dragon Torch Tinkerer',
	'Workshop Robot',
	'Sky Pirate'
];

/** Viking portrait ids appended after the party portraits, in sheet reading order. */
const VIKING_IDS = [
	'party-viking-jarl',
	'party-viking-shieldmaiden',
	'party-viking-runesmith',
	'party-viking-skald',
	'party-viking-navigator',
	'party-viking-raider',
	'party-viking-shield-captain',
	'party-viking-scout',
	'party-viking-seeress'
];

/** Viking portrait display names in the same order as {@link VIKING_IDS}. */
const VIKING_NAMES = [
	'Jarl',
	'Shieldmaiden',
	'Runesmith',
	'Skald',
	'Navigator',
	'Raider',
	'Shield Captain',
	'Scout',
	'Seeress'
];

/** Retired v2 portrait ids in their stable picker/slot order (frozen migration data). */
const RETIRED_V2_IDS = [
	'shieldmaiden',
	'wandering-bard',
	'northern-lord',
	'winged-warden',
	'dwarven-smith',
	'fae-scout',
	'manticore',
	'forest-drake',
	'ember-dragon',
	'enchanted-owl',
	'unicorn',
	'griffin',
	'stone-gargoyle',
	'phoenix',
	'dire-wolf',
	'rune-raven',
	'court-sorcerer',
	'ivory-mage',
	'longbow-ranger',
	'oath-knight',
	'hooded-rogue',
	'abbey-healer'
];

/** Expected current successor for each retired v2 id, in the same order. */
const SUCCESSOR_IDS = [
	'party-viking-shieldmaiden',
	'party-viking-skald',
	'party-viking-jarl',
	'party-viking-navigator',
	'party-viking-runesmith',
	'party-viking-scout',
	'party-viking-raider',
	'party-dragon-torch-tinkerer',
	'party-red-mage',
	'party-viking-seeress',
	'party-kitsune',
	'party-viking-shield-captain',
	'party-stone-golem',
	'party-spark-artificer',
	'party-gnome',
	'party-ninja',
	'party-black-mage',
	'party-airship-engineer',
	'party-warrior',
	'party-demolition-expert',
	'party-bard',
	'party-healer'
];

/** Legacy (pre-v2) portrait ids in their original slot order. */
const LEGACY_IDS = [
	'viking-shieldmaiden',
	'viking-skald',
	'viking-jarl',
	'valkyrie-warden',
	'forge-bot',
	'sprite-bot',
	'crimson-gnome',
	'emerald-gnome',
	'ember-dragon',
	'arcane-owl',
	'ember-kitsune',
	'clockwork-griffin',
	'rune-golem',
	'moon-phoenix',
	'timber-wolf',
	'rune-raven',
	'black-mage',
	'white-mage',
	'forest-ranger',
	'oath-knight',
	'shadow-rogue',
	'dawn-healer'
];

describe('avatar portraits', () => {
	it('ships exactly the 28 current portraits as optimized WebPs in stable order', () => {
		expect(AVATAR_PORTRAITS).toHaveLength(28);
		expect(AVATAR_PORTRAITS.map((portrait) => portrait.id)).toEqual([...PARTY_IDS, ...VIKING_IDS]);
		expect(AVATAR_PORTRAITS.slice(0, 19).map((portrait) => portrait.name)).toEqual(PARTY_NAMES);
		expect(AVATAR_PORTRAITS.slice(19).map((portrait) => portrait.name)).toEqual(VIKING_NAMES);
		expect(new Set(AVATAR_PORTRAITS.map((portrait) => portrait.id)).size).toBe(28);
		expect(new Set(AVATAR_PORTRAITS.map((portrait) => portrait.src)).size).toBe(28);
		for (const [index, portrait] of AVATAR_PORTRAITS.entries()) {
			expect(portrait.category, portrait.id).toBe(index < 19 ? 'Party portraits' : 'Vikings');
			// Same-origin only: no remote portrait loads.
			expect(portrait.src).toBe(`/avatars-party-v1/${portrait.id}.webp`);
			const file = join(process.cwd(), 'static', portrait.src);
			expect(existsSync(file), portrait.id).toBe(true);
			const bytes = readFileSync(file);
			// Individual 192x192 crops, nowhere near the 1600x1600 source sheets.
			expect(bytes.length, portrait.id).toBeGreaterThan(0);
			expect(bytes.length, portrait.id).toBeLessThan(32_768);
			expect(webpDimensions(bytes), portrait.id).toEqual({ width: 192, height: 192 });
		}
		const totalBytes = AVATAR_PORTRAITS.reduce(
			(sum, portrait) => sum + statSync(join(process.cwd(), 'static', portrait.src)).size,
			0
		);
		expect(totalBytes).toBeLessThan(524_288);
	});

	it('no longer ships retired portrait art and retired ids are not current', () => {
		expect(existsSync(join(process.cwd(), 'static', 'avatars-astra-v1'))).toBe(false);
		expect(existsSync(join(process.cwd(), 'static', 'avatars'))).toBe(false);
		for (const retiredId of [...RETIRED_V2_IDS, ...LEGACY_IDS]) {
			expect(isAvatarId(retiredId), retiredId).toBe(false);
			expect(avatarById(retiredId), retiredId).toBeUndefined();
		}
	});

	it('records the sheet provenance without claiming official branding', () => {
		const notice = readFileSync(
			join(process.cwd(), 'static/avatars-party-v1/NOTICE.txt'),
			'utf8'
		).replace(/\s+/g, ' ');
		expect(notice).toContain('1600x1600');
		expect(notice).toContain('4x4');
		expect(notice).toContain('2x2 sheet (800x800 cells)');
		expect(notice).toContain('3x3 sheet');
		expect(notice).toContain('Coin Merchant crop ships under the `party-goblin` portrait id');
		expect(notice).toContain('The 28 WebP portraits');
		expect(notice).toContain('directed by Astra');
		expect(notice).toContain('No official or franchise branding is claimed');
		expect(notice).toContain('not presented as an exact or official Vaelworks robot');
		expect(notice).toContain('none of the sheets is shipped');
		expect(notice).toContain('No compatibility-only portrait assets are kept');
	});

	it('maps every legacy alias and retired v2 id to its declared successor', () => {
		expect(Object.entries(LEGACY_AVATAR_ID_ALIASES)).toEqual(
			LEGACY_IDS.map((legacyId, index) => [legacyId, RETIRED_V2_IDS[index]])
		);
		expect(Object.entries(RETIRED_AVATAR_SUCCESSORS)).toEqual(
			RETIRED_V2_IDS.map((retiredId, index) => [retiredId, SUCCESSOR_IDS[index]])
		);
		expect(new Set(Object.values(RETIRED_AVATAR_SUCCESSORS)).size).toBe(22);
		for (const target of Object.values(RETIRED_AVATAR_SUCCESSORS)) {
			expect(isAvatarId(target), target).toBe(true);
		}
		LEGACY_IDS.forEach((legacyId, index) => {
			expect(canonicalAvatarId(legacyId), legacyId).toBe(SUCCESSOR_IDS[index]);
		});
		RETIRED_V2_IDS.forEach((retiredId, index) => {
			expect(canonicalAvatarId(retiredId), retiredId).toBe(SUCCESSOR_IDS[index]);
		});
		// Legacy black-mage chains black-mage -> court-sorcerer -> party-black-mage.
		expect(canonicalAvatarId('black-mage')).toBe('party-black-mage');
		// Current ids (party choices included) pass through untouched.
		for (const currentId of [...PARTY_IDS, ...VIKING_IDS]) {
			expect(canonicalAvatarId(currentId), currentId).toBe(currentId);
		}
		expect(canonicalAvatarId('bogus')).toBeNull();
		expect(canonicalAvatarId(null)).toBeNull();
		expect(canonicalAvatarId(42)).toBeNull();
		expect(canonicalAvatarId('__proto__')).toBeNull();
		expect(avatarById(undefined)).toBeUndefined();
	});

	it('migration is idempotent, so it cannot loop', () => {
		for (const id of [...LEGACY_IDS, ...RETIRED_V2_IDS, ...PARTY_IDS, ...VIKING_IDS]) {
			expect(canonicalAvatarId(canonicalAvatarId(id)), id).toBe(canonicalAvatarId(id));
		}
	});

	it('assigns portraits deterministically from the whole 28-portrait catalog', () => {
		// Pinned FNV-1a vectors under the current catalog (hash % 28). This is
		// the accepted one-time change of auto-assigned visuals: assignment is
		// derived from the local id, never stored, and stable from here on.
		expect(stableHash('local-test-id')).toBe(1150813631);
		expect(stableHash('')).toBe(2166136261);
		expect(stableHash('local-test-id')).toBe(stableHash('local-test-id'));
		expect(assignedAvatar('local-test-id')).toBe(assignedAvatar('local-test-id'));
		expect(assignedAvatar('local-test-id').id).toBe(
			AVATAR_PORTRAITS[stableHash('local-test-id') % AVATAR_PORTRAITS.length].id
		);
		expect(assignedAvatar('local-test-id').id).toBe('party-viking-navigator');
		expect(assignedAvatar('').id).toBe('party-gnome');
		expect(assignedAvatar('local-pending').id).toBe('party-sky-pirate');
		// Every current portrait is reachable by deterministic assignment.
		const assigned = new Set<string>();
		for (let index = 0; index < 200; index += 1) {
			assigned.add(assignedAvatar(`profile-${index}`).id);
		}
		expect(assigned).toEqual(new Set([...PARTY_IDS, ...VIKING_IDS]));
	});

	it('resolves saved party choices unchanged and retired choices to successors', () => {
		expect(resolveAvatar('local-test-id', null)).toEqual(assignedAvatar('local-test-id'));
		expect(resolveAvatar('local-test-id', 'party-sky-pirate').id).toBe('party-sky-pirate');
		expect(resolveAvatar('local-test-id', 'party-goblin').id).toBe('party-goblin');
		expect(resolveAvatar('local-test-id', 'party-viking-jarl').id).toBe('party-viking-jarl');
		expect(resolveAvatar('local-test-id', 'griffin').id).toBe('party-viking-shield-captain');
		expect(resolveAvatar('local-test-id', 'viking-skald').id).toBe('party-viking-skald');
		expect(resolveAvatar('local-test-id', 'black-mage').id).toBe('party-black-mage');
		expect(resolveAvatar('local-test-id', 'bogus').id).toBe(assignedAvatar('local-test-id').id);
		expect(isAvatarId('party-viking-jarl')).toBe(true);
		expect(isAvatarId('griffin')).toBe(false);
		expect(isAvatarId('viking-jarl')).toBe(false);
		expect(isAvatarId('shieldmaiden')).toBe(false);
	});
});

describe('personal settings', () => {
	afterEach(() => {
		localStorage.clear();
		vi.restoreAllMocks();
	});

	it('sanitizes unknown stored values field by field', () => {
		const clean = sanitizePersonalSettings(
			{
				localId: 'keep-me',
				displayName: '  Ada  ',
				avatarOverride: 'not-a-portrait',
				density: 'roomy',
				motion: 'sometimes',
				// Legacy v1 skin fields are consumed by theme migration
				// and never carried into the sanitized profile.
				skin: 'halloween',
				skinMotionAllowed: true
			},
			'fallback-id'
		);
		expect(clean).toEqual({
			version: 1,
			localId: 'keep-me',
			displayName: 'Ada',
			avatarOverride: null,
			density: 'comfortable',
			motion: 'system'
		});
		expect('skin' in clean).toBe(false);
		expect(sanitizePersonalSettings(null, 'fallback-id').localId).toBe('fallback-id');
		expect(sanitizePersonalSettings('junk', 'fallback-id').displayName).toBe('Local user');
	});

	it('migrates every legacy portrait override and preserves unrelated preferences', () => {
		LEGACY_IDS.forEach((legacyId, index) => {
			const migrated = sanitizePersonalSettings(
				{
					localId: 'keep-me',
					displayName: '  Ada  ',
					avatarOverride: legacyId,
					density: 'compact',
					motion: 'allowed',
					skin: 'halloween',
					skinMotionAllowed: true
				},
				'fallback-id'
			);
			expect(migrated.avatarOverride, legacyId).toBe(SUCCESSOR_IDS[index]);
			expect(migrated.localId, legacyId).toBe('keep-me');
			expect(migrated.displayName, legacyId).toBe('Ada');
			expect(migrated.density, legacyId).toBe('compact');
			expect(migrated.motion, legacyId).toBe('allowed');
			// Legacy skin fields are consumed by the v2 theme migration
			// and never carried into the sanitized profile.
			expect('skin' in migrated, legacyId).toBe(false);
			expect('skinMotionAllowed' in migrated, legacyId).toBe(false);
		});
		// Canonical ids (including party portraits) and null pass through untouched.
		// A retired v2 id migrates to its current successor.
		expect(sanitizePersonalSettings({ avatarOverride: 'phoenix' }, 'x').avatarOverride).toBe(
			'party-spark-artificer'
		);
		expect(
			sanitizePersonalSettings({ avatarOverride: 'party-sky-pirate' }, 'x').avatarOverride
		).toBe('party-sky-pirate');
		expect(sanitizePersonalSettings({ avatarOverride: null }, 'x').avatarOverride).toBeNull();
	});

	it('migrates a stored legacy override on load without writing back until the next commit', () => {
		const stored = {
			version: 1,
			localId: 'local-test-id',
			displayName: 'Ada',
			avatarOverride: 'viking-skald',
			density: 'compact',
			motion: 'allowed',
			skin: 'halloween',
			skinMotionAllowed: true
		};
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, JSON.stringify(stored));
		const loaded = loadPersonalSettings();
		expect(loaded.error).toBeNull();
		expect(loaded.settings.avatarOverride).toBe('party-viking-skald');
		expect(loaded.settings.localId).toBe('local-test-id');
		expect(loaded.settings.displayName).toBe('Ada');
		expect(loaded.settings.density).toBe('compact');
		expect(loaded.settings.motion).toBe('allowed');
		expect('skin' in loaded.settings).toBe(false);
		expect('skinMotionAllowed' in loaded.settings).toBe(false);
		// Read-time migration is in memory only: storage still holds the
		// legacy id until a successful commit (here an unrelated edit).
		// The retired skin fields drop out on that commit; the v2 theme
		// migration (prepaint/hydration) already consumed them.
		const rawBefore = JSON.parse(storedRaw()) as Record<string, unknown>;
		expect(rawBefore.avatarOverride).toBe('viking-skald');
		expect(persistPersonalSettings({ ...loaded.settings, motion: 'reduced' })).toBeNull();
		const rawAfter = JSON.parse(storedRaw()) as Record<string, unknown>;
		expect(rawAfter.avatarOverride).toBe('party-viking-skald');
		expect(rawAfter.motion).toBe('reduced');
		expect(rawAfter.density).toBe('compact');
		expect(rawAfter.skin).toBeUndefined();
	});

	it('keeps a migrated override in memory when storage denies the next save', () => {
		localStorage.setItem(
			PERSONAL_SETTINGS_STORAGE_KEY,
			JSON.stringify({
				version: 1,
				localId: 'local-test-id',
				displayName: 'Ada',
				avatarOverride: 'dawn-healer',
				density: 'comfortable',
				motion: 'system',
				skin: 'professional',
				skinMotionAllowed: false
			})
		);
		const loaded = loadPersonalSettings();
		expect(loaded.settings.avatarOverride).toBe('party-healer');
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		// The denied commit reports the storage error; the in-memory
		// settings (with the migrated canonical id) still apply.
		expect(persistPersonalSettings({ ...loaded.settings, displayName: 'Ada L.' })).toMatch(
			/Personal settings could not be saved/
		);
		expect(loaded.settings.avatarOverride).toBe('party-healer');
	});

	it('bounds display names and falls back when empty', () => {
		expect(sanitizeDisplayName('   ')).toBe('Local user');
		expect(sanitizeDisplayName(42)).toBe('Local user');
		expect(sanitizeDisplayName(` ${'x'.repeat(60)} `)).toHaveLength(40);
	});

	it('persists, reloads, and keeps the local id stable', () => {
		const first = loadPersonalSettings();
		expect(first.error).toBeNull();
		expect(first.settings.localId).not.toBe('local-pending');
		const edited = {
			...first.settings,
			displayName: 'Ada',
			avatarOverride: 'party-viking-jarl',
			density: 'compact' as const,
			motion: 'allowed' as const
		};
		expect(persistPersonalSettings(edited)).toBeNull();
		const reloaded = loadPersonalSettings();
		expect(reloaded.settings).toEqual(edited);
		expect(PERSONAL_SETTINGS_STORAGE_KEY).toBe('vaelstan:sample-workspace:personal-settings:v1');
		// A party portrait override round-trips through storage unchanged.
		const withParty = { ...edited, avatarOverride: 'party-sky-pirate' };
		expect(persistPersonalSettings(withParty)).toBeNull();
		expect(loadPersonalSettings().settings).toEqual(withParty);
	});

	it('falls back to defaults with an error when storage is corrupt or failing', () => {
		localStorage.setItem(PERSONAL_SETTINGS_STORAGE_KEY, '{not json');
		const corrupt = loadPersonalSettings();
		expect(corrupt.settings.displayName).toBe('Local user');
		expect(corrupt.error).toMatch(/Personal settings could not be saved/);

		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota exceeded');
		});
		expect(persistPersonalSettings(defaultPersonalSettings('local-x'))).toMatch(
			/Personal settings could not be saved/
		);
	});

	it('applies density and motion as root attributes only, never theme attributes', () => {
		const root = document.createElement('html');
		const settings = {
			...defaultPersonalSettings('local-x'),
			density: 'compact' as const,
			motion: 'reduced' as const
		};
		applyPersonalSettings(settings, root);
		expect(root.getAttribute('data-vael-density')).toBe('compact');
		expect(root.getAttribute('data-vael-motion')).toBe('reduced');
		// The whole-theme preference owns data-vael-theme/data-theme;
		// personal settings never set a skin or theme attribute.
		expect(root.hasAttribute('data-vael-theme')).toBe(false);
		expect(root.hasAttribute('data-vael-skin')).toBe(false);
		expect(root.hasAttribute('data-vael-skin-motion')).toBe(false);
	});
});

/** Raw stored personal-settings JSON (test helper; storage is seeded). */
function storedRaw(): string {
	return localStorage.getItem(PERSONAL_SETTINGS_STORAGE_KEY) ?? '{}';
}
