import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

function luminance(hex: string): number {
	const rgb = [1, 3, 5].map((i) => {
		const v = Number.parseInt(hex.slice(i, i + 2), 16) / 255;
		return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
	});
	return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
}

function ratio(a: string, b: string): number {
	const la = luminance(a);
	const lb = luminance(b);
	return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

/** sRGB-space mix matching `color-mix(in srgb, muted 72%, primary 28%)`. */
function placeholderInk(muted: string, primary: string): string {
	const mix = (i: number) => {
		const m = Number.parseInt(muted.slice(i, i + 2), 16);
		const p = Number.parseInt(primary.slice(i, i + 2), 16);
		return Math.round(m * 0.72 + p * 0.28)
			.toString(16)
			.padStart(2, '0');
	};
	return `#${mix(1)}${mix(3)}${mix(5)}`;
}

describe('placeholder contrast across all built-in themes', () => {
	it('keeps placeholder ink at or above 4.5:1 on every surface', () => {
		const dir = join(process.cwd(), '../vaelstan-themes/src/builtins');
		// Derived from the generated registry, never hand-listed: a newly
		// registered theme is covered automatically.
		const picker = JSON.parse(readFileSync(join(dir, 'picker-extended.json'), 'utf8')) as {
			themes: Array<{ id: string }>;
		};
		const ids = picker.themes.map((theme) => theme.id).filter((id) => id !== 'system');
		expect(ids.length).toBe(52);
		for (const id of ids) {
			const path = existsSync(join(dir, `${id}.json`))
				? join(dir, `${id}.json`)
				: join(dir, 'pack', `${id}.json`);
			const theme = JSON.parse(readFileSync(path, 'utf8')) as {
				tokens: Record<string, string>;
			};
			const ink = placeholderInk(
				theme.tokens['--vael-text-muted'],
				theme.tokens['--vael-text-primary']
			);
			for (const surface of [
				'--vael-bg-canvas',
				'--vael-bg-surface',
				'--vael-bg-elevated',
				'--vael-bg-sunken'
			]) {
				const r = ratio(ink, theme.tokens[surface]);
				expect(r, `${id} placeholder on ${surface}`).toBeGreaterThanOrEqual(4.5);
			}
		}
	});

	it('uses the derived placeholder ink in the shared input controls', () => {
		for (const file of [
			'src/lib/components/ui/input/input.svelte',
			'src/lib/components/ui/textarea/textarea.svelte'
		]) {
			const source = readFileSync(join(process.cwd(), file), 'utf8');
			expect(source, file).toContain('placeholder:text-[var(--vael-placeholder-ink)]');
			expect(source, file).not.toMatch(/placeholder:text-muted-foreground\/\d+/);
		}
	});
});
