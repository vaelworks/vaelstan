import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import WorkspaceFileTree from '#lib/components/workspace/WorkspaceFileTree.svelte';
import { SAMPLE_FILES } from '#lib/workspace/files.js';

function noop(): void {}

/** The folder row's glyph artwork (the `data-file-icon="folder"` wrapper's SVG). */
function folderGlyph(row: HTMLElement): string {
	const svg = row.querySelector('[data-file-icon="folder"] svg');
	expect(svg, 'folder glyph').not.toBeNull();
	expect(row.querySelector('[data-file-icon="folder"]')?.className).toContain('w-4');
	return svg?.innerHTML ?? '';
}

afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
});

describe('workspace file tree', () => {
	it('renders real folder rows with expand/collapse over bundled paths', async () => {
		render(WorkspaceFileTree, {
			props: {
				files: SAMPLE_FILES,
				activePath: 'src/main.ts',
				selectedPath: null,
				idPrefix: 'tree-test',
				ariaLabel: 'Workspace files',
				onActivateFile: noop
			}
		});

		const srcFolder = screen.getByRole('button', { name: 'src folder' });
		expect(srcFolder.getAttribute('aria-expanded')).toBe('true');
		// The folder glyph itself tracks expansion (open folder while
		// expanded), alongside the chevron.
		const openGlyph = folderGlyph(srcFolder);
		// Visible file text is the basename; folders are separate rows.
		const searchRow = screen.getByRole('button', { name: 'src/lib/search.ts' });
		expect(searchRow.querySelector('.truncate')?.textContent).toBe('search.ts');
		// True nesting is visible: src/lib sits inside src's indented
		// child list, not level with src.
		const libFolder = screen.getByRole('button', { name: 'src/lib folder' });
		expect(libFolder.closest('li')?.parentElement?.className).toContain('ml-5');
		expect(screen.getByRole('button', { name: 'src/lib folder' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'config folder' })).toBeTruthy();

		await fireEvent.click(srcFolder);
		expect(srcFolder.getAttribute('aria-expanded')).toBe('false');
		// Collapsing swaps the glyph to the closed folder (actual SVG
		// artwork changes) while the row and chevron stay.
		const closedGlyph = folderGlyph(srcFolder);
		expect(closedGlyph).not.toBe(openGlyph);
		expect(screen.queryByRole('button', { name: 'src/lib/search.ts' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'src/main.ts' })).toBeNull();

		await fireEvent.click(srcFolder);
		// Re-expanding restores the exact open-folder artwork.
		expect(folderGlyph(srcFolder)).toBe(openGlyph);
		expect(screen.getByRole('button', { name: 'src/lib/search.ts' })).toBeTruthy();
	});

	it('activates files by row click and marks the active file current', async () => {
		const onActivateFile = vi.fn();
		render(WorkspaceFileTree, {
			props: {
				files: SAMPLE_FILES,
				activePath: 'config/workspace.yaml',
				selectedPath: null,
				idPrefix: 'tree-active',
				onActivateFile
			}
		});

		const active = screen.getByRole('button', { name: 'config/workspace.yaml' });
		expect(active.getAttribute('aria-current')).toBe('true');
		await fireEvent.click(screen.getByRole('button', { name: 'README.md' }));
		expect(onActivateFile).toHaveBeenCalledWith('README.md');
	});

	it('supports arrow, Home/End, expand, and collapse keyboard navigation', async () => {
		render(WorkspaceFileTree, {
			props: {
				files: SAMPLE_FILES,
				activePath: null,
				selectedPath: null,
				idPrefix: 'tree-keys',
				onActivateFile: noop
			}
		});

		const configFolder = screen.getByRole('button', { name: 'config folder' });
		configFolder.focus();
		expect(document.activeElement).toBe(configFolder);

		// ArrowDown moves to the next visible row (config's first file).
		await fireEvent.keyDown(configFolder, { key: 'ArrowDown' });
		expect(document.activeElement).toBe(screen.getByRole('button', { name: 'config/notes.json' }));

		// ArrowLeft on a file returns focus to its parent folder.
		const notesRow = screen.getByRole('button', { name: 'config/notes.json' });
		await fireEvent.keyDown(notesRow, { key: 'ArrowLeft' });
		expect(document.activeElement).toBe(configFolder);

		// ArrowLeft on the expanded folder collapses it; ArrowRight re-expands.
		// The folder glyph follows: open -> closed -> the same open artwork.
		const openGlyph = folderGlyph(configFolder);
		await fireEvent.keyDown(configFolder, { key: 'ArrowLeft' });
		expect(configFolder.getAttribute('aria-expanded')).toBe('false');
		expect(folderGlyph(configFolder)).not.toBe(openGlyph);
		expect(screen.queryByRole('button', { name: 'config/notes.json' })).toBeNull();
		await fireEvent.keyDown(configFolder, { key: 'ArrowRight' });
		expect(configFolder.getAttribute('aria-expanded')).toBe('true');
		expect(folderGlyph(configFolder)).toBe(openGlyph);
		expect(screen.getByRole('button', { name: 'config/notes.json' })).toBeTruthy();

		// Home/End jump to the first/last visible rows.
		await fireEvent.keyDown(configFolder, { key: 'End' });
		expect(document.activeElement).toBe(screen.getByRole('button', { name: 'README.md' }));
		const lastRow = screen.getByRole('button', { name: 'README.md' });
		await fireEvent.keyDown(lastRow, { key: 'Home' });
		expect(document.activeElement).toBe(configFolder);
	});
});
