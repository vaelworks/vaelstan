import { afterEach, describe, expect, it, vi } from 'vitest';
import { SAMPLE_FILES } from '#lib/workspace/files.js';
import { lineColumnAt, searchContents } from '#lib/workspace/search.js';
import { loadSavedFiles, persistSavedFile } from '#lib/workspace/storage.js';

describe('searchContents', () => {
	it('finds literal matches with file, line, and offset', () => {
		const hits = searchContents(SAMPLE_FILES, 'literal');
		expect(hits.length).toBeGreaterThan(0);
		for (const hit of hits) {
			const file = SAMPLE_FILES.find((entry) => entry.path === hit.path);
			expect(file).toBeDefined();
			expect(file?.content.slice(hit.offset, hit.offset + hit.matchLength).toLowerCase()).toBe(
				'literal'
			);
			expect(file?.content.split('\n')[hit.line - 1]?.toLowerCase()).toContain('literal');
		}
	});

	it('is case-insensitive and treats regex characters literally', () => {
		const files = [{ path: 'a.txt', content: 'Press .* to search\nNo match here\n' }];
		expect(searchContents(files, '.*')).toEqual([
			expect.objectContaining({ path: 'a.txt', line: 1, matchLength: 2 })
		]);
		expect(searchContents(files, 'press')).toHaveLength(1);
	});

	it('returns nothing for an empty query', () => {
		expect(searchContents(SAMPLE_FILES, '  ')).toEqual([]);
		expect(searchContents(SAMPLE_FILES, '')).toEqual([]);
	});

	it('searches current drafts, not just bundled content', () => {
		const files = [{ path: 'a.txt', content: 'brand new phrase\n' }];
		expect(searchContents(files, 'brand new')).toHaveLength(1);
	});
});

describe('lineColumnAt', () => {
	it('computes 1-based line and column', () => {
		expect(lineColumnAt('abc\ndef\nghi', 0)).toEqual({ line: 1, column: 1 });
		expect(lineColumnAt('abc\ndef\nghi', 3)).toEqual({ line: 1, column: 4 });
		expect(lineColumnAt('abc\ndef\nghi', 4)).toEqual({ line: 2, column: 1 });
		expect(lineColumnAt('abc\ndef', 7)).toEqual({ line: 2, column: 4 });
	});

	it('clamps offsets outside the content', () => {
		expect(lineColumnAt('abc', 99)).toEqual({ line: 1, column: 4 });
		expect(lineColumnAt('abc', -5)).toEqual({ line: 1, column: 1 });
	});
});

describe('browser-local storage', () => {
	afterEach(() => {
		localStorage.clear();
		vi.restoreAllMocks();
	});

	it('round-trips a saved file', () => {
		expect(persistSavedFile('src/main.ts', 'edited\n')).toBeNull();
		expect(loadSavedFiles()).toEqual({ saved: { 'src/main.ts': 'edited\n' }, error: null });
	});

	it('surfaces write failures instead of throwing', () => {
		vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
			throw new Error('quota');
		});
		expect(persistSavedFile('src/main.ts', 'edited\n')).toMatch(/Could not save/);
	});

	it('surfaces unreadable saved data', () => {
		localStorage.setItem('vaelstan:sample-workspace:saved-files:v1', '{not json');
		const result = loadSavedFiles();
		expect(result.saved).toEqual({});
		expect(result.error).toMatch(/could not be read/);
	});
});
