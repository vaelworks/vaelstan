import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Regression guard for straight (0px) borders: the shared radius tokens are
 * 0px, expressive-theme CSS carries no curved box radii, and no box/control
 * utility in `ui/src/` may curve a border. Circular geometry stays only
 * where it is semantically circular: avatars, radio indicators, palette
 * swatch dots, and tiny status dots (plus the HolidayMotion snowflake).
 */

const SRC = join(process.cwd(), 'src');
const GENERATED_CSS = join(process.cwd(), '../vaelstan-themes/src/builtins/generated.css');

const ROUNDED_TOKEN =
	/rounded(?:-(?:ss|se|es|ee|s|e|t|b|l|r))?(?:-(?:sm|md|lg|xl|2xl|3xl|4xl|full|none)|\-\[[^\]]*\]|\-\([^)]*\))?!?/g;
const BARE_ROUNDED = /(?<![\w-])rounded(?![\w-])/;
const BORDER_RADIUS = /border-radius:\s*([^;}\n"]+);?/g;

/** Files whose local variable is named `rounded` (not a CSS class). */
const VARIABLE_ROUNDED_FILES = ['lib/background/personal-background.ts', 'lib/metrics/client.ts'];

/** True when a `rounded-full` token is a semantically circular dot/avatar. */
function isCircularAllowlist(relPath: string, line: string): boolean {
	if (relPath.includes('/ui/avatar/') || relPath.includes('/ui/radio-group/')) return true;
	// Palette swatch dots in the theme / editor-palette pickers.
	if (line.includes('size-5 shrink-0 rounded-full ring-1')) return true;
	// Account trigger wraps the circular local avatar.
	if (line.includes('size-11 min-h-11 min-w-11 shrink-0 rounded-full')) return true;
	// Selected-portrait check badge in the profile dialog.
	if (line.includes('size-3.5 rounded-full bg-background')) return true;
	// Tiny status dots (editor dirty dot, file-tree current dot).
	if (/size-1\.5/.test(line) && line.includes('rounded-full') && line.includes('bg-primary')) {
		return true;
	}
	// Calendar event/legend dots are size-2 / size-2.5 circles only.
	if (
		relPath.endsWith('CalendarRoute.svelte') &&
		/size-2(?:\.5)?\s/.test(line) &&
		line.includes('rounded-full')
	) {
		return true;
	}
	return false;
}

function* sourceFiles(dir: string): Generator<string> {
	for (const entry of readdirSync(dir)) {
		const path = join(dir, entry);
		if (statSync(path).isDirectory()) {
			yield* sourceFiles(path);
		} else if (/\.(?:svelte|ts|css)$/.test(entry)) {
			yield path;
		}
	}
}

describe('straight 0px borders', () => {
	it('sets every shared radius token to 0px in the generated sheet', () => {
		const css = readFileSync(GENERATED_CSS, 'utf8');
		expect(css).toContain('--vael-radius-sm: 0px;');
		expect(css).toContain('--vael-radius-md: 0px;');
		expect(css).toContain('--vael-radius-lg: 0px;');
		expect(css).not.toMatch(/--vael-radius-(?:sm|md|lg): (?!0px;)/);
	});

	it('maps the Tailwind radius scale onto the 0px vael tokens', () => {
		const appCss = readFileSync(join(SRC, 'app.css'), 'utf8');
		for (const name of ['sm', 'md', 'lg', 'xl', '2xl', '3xl', '4xl']) {
			expect(appCss, `--radius-${name}`).toContain(`--radius-${name}: var(--vael-radius-`);
		}
		expect(appCss).toContain('--radius: var(--vael-radius-md);');
	});

	it('allows no curved border utility on boxes or controls in ui/src', () => {
		const violations: string[] = [];
		for (const file of sourceFiles(SRC)) {
			const rel = relative(SRC, file).split('\\').join('/');
			if (VARIABLE_ROUNDED_FILES.includes(rel)) continue;
			const lines = readFileSync(file, 'utf8').split('\n');
			lines.forEach((line, index) => {
				const trimmed = line.trimStart();
				if (trimmed.startsWith('//') || trimmed.startsWith('/*') || trimmed.startsWith('*')) {
					return;
				}
				for (const match of line.matchAll(ROUNDED_TOKEN)) {
					const token = match[0];
					const isNone = /-none!?$/.test(token);
					if (isNone) continue;
					if (token.includes('-full') && isCircularAllowlist(rel, line)) continue;
					violations.push(`${rel}:${index + 1}: ${token}`);
				}
				if (!line.includes('rounded-') && BARE_ROUNDED.test(line)) {
					if (line.includes('class') || line.includes('cn(') || line.includes('base:')) {
						violations.push(`${rel}:${index + 1}: bare rounded`);
					}
				}
			});
		}
		expect(violations).toEqual([]);
	});

	it('allows no non-zero border-radius except the snowflake ornament dot', () => {
		const violations: string[] = [];
		for (const file of sourceFiles(SRC)) {
			const rel = relative(SRC, file).split('\\').join('/');
			const text = readFileSync(file, 'utf8');
			for (const match of text.matchAll(BORDER_RADIUS)) {
				const value = match[1].trim();
				if (value === '0px' || value === '0') continue;
				if (rel.endsWith('HolidayMotion.svelte') && value === '999px') continue;
				const lineNo = text.slice(0, match.index).split('\n').length;
				violations.push(`${rel}:${lineNo}: border-radius: ${value}`);
			}
		}
		expect(violations).toEqual([]);
	});

	it('keeps core box/button/card/input/tab primitives straight', () => {
		const core = [
			'lib/components/ui/button/button.svelte',
			'lib/components/ui/card/card.svelte',
			'lib/components/ui/card/card-header.svelte',
			'lib/components/ui/card/card-footer.svelte',
			'lib/components/ui/input/input.svelte',
			'lib/components/ui/textarea/textarea.svelte',
			'lib/components/ui/tabs/tabs-list.svelte',
			'lib/components/ui/tabs/tabs-trigger.svelte',
			'lib/components/ui/badge/badge.svelte',
			'lib/components/ui/dialog/dialog-content.svelte',
			'lib/components/ui/alert-dialog/alert-dialog-content.svelte',
			'lib/components/ui/command/command.svelte',
			'lib/components/ui/checkbox/checkbox.svelte',
			'lib/components/ui/switch/switch.svelte',
			'lib/components/ui/select/select-trigger.svelte',
			'lib/components/app/AppShell.svelte'
		];
		for (const rel of core) {
			const text = readFileSync(join(SRC, rel), 'utf8');
			const curved = [...text.matchAll(ROUNDED_TOKEN)].filter(
				(match) => !/-none!?$/.test(match[0])
			);
			expect(
				curved.map((match) => match[0]),
				rel
			).toEqual([]);
			expect(text, rel).toMatch(/rounded(?:-(?:t|b|l|r|s|e))?-none/);
		}
	});
});
