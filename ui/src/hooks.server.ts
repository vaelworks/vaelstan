/**
 * Inline Layer 0 + boot in the document head (vael-themes v2, Three layers).
 *
 * Both generated token sheets are inlined into every served/prerendered HTML
 * page before first paint, in both the server and static builds: no external
 * requests, no script stall, no colour flash. The core sheet
 * (`generated.css`, all 22 core themes plus the bare-root `system` fallback,
 * ≤ 4096 bytes gzipped) comes first; the additive pack sheet (`pack.css`,
 * the 30 extension themes, ≤ 4096 bytes gzipped, both together ≤ 8192) comes
 * immediately after it and inherits the core sheet's fixed lines and system
 * fallbacks. The extended generated boot script (all 52 themes) is inlined
 * with it. Per-theme Layer 1 structure loads lazily on selection
 * (`lib/theme-structure.ts`); Layer 2 art follows its own gates.
 *
 * The external `/theme-prepaint.js` tag in `app.html` stays as the anchor
 * this hook replaces (and as a graceful fallback if a chunk boundary ever
 * split the tag) — the shipped static copy is the extended script, generated
 * from the same registry and drift-checked against the snapshot in tests.
 */
import type { Handle } from '@sveltejs/kit/hooks';
import generatedCss from '../../vaelstan-themes/src/builtins/generated.css?raw';
import packCss from '../../vaelstan-themes/src/builtins/pack.css?raw';
import prepaintJs from '../../vaelstan-themes/src/builtins/prepaint-extended.js?raw';

const EXTERNAL_PREPAINT = '<script src="/theme-prepaint.js"></script>';

export const handle: Handle = async ({ event, resolve }) => {
	return resolve(event, {
		transformPageChunk: ({ html }) =>
			html
				// Function replacers: the generated text may contain `$`
				// sequences that String.replace would otherwise interpret.
				.replace(EXTERNAL_PREPAINT, () => `<script>${prepaintJs}</script>`)
				.replace(
					'</head>',
					() =>
						`<style data-vael-layer0>\n${generatedCss}</style>\n<style data-vael-pack>\n${packCss}</style>\n</head>`
				)
	});
};
