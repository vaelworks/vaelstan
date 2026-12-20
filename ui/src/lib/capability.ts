/**
 * Build-time backend capability: the single resolution point for whether
 * this artifact may talk to a same-origin backend at all.
 *
 * The mode is a property of the artifact, named by the build script —
 * never probed at runtime (a probe is itself an unavailable request on a
 * static host, and SPA fallbacks answer it with misleading HTML):
 *
 * - `pnpm build` (and `pnpm dev` under a running `vaelstan-server`)
 *   is the **server** artifact: chat, server logs, and diagnostics use
 *   `/api/*` on the same origin. The default build stays server so the
 *   documented `vaelstan-server` flow keeps working unchanged.
 * - `pnpm build:static` (and `pnpm dev`, see `ui/package.json`) is the
 *   **static** artifact for previews/static hosts with no backend: it
 *   makes no `/api/*` requests at all and shows browser-local views
 *   instead (see `activity/`).
 *
 * Resolution is fail-closed: `static` → static; `server` or undefined
 * (plain `pnpm build`, component tests) → server; anything else →
 * static. The vite config also throws at build time on an unknown
 * `VAELSTAN_BACKEND_MODE`, so a typo fails the build instead of
 * shipping a silently wrong artifact; this runtime rule is the second
 * line of defence for bundles built without that config.
 */

/** Whether this artifact was built for a same-origin backend. */
export type BackendMode = 'server' | 'static';

/** Resolved capability for this artifact. */
export interface UiCapability {
	/** Build-time mode named by the build script. */
	mode: BackendMode;
	/** True only in server mode; gates every `/api/*` code path. */
	hasBackend: boolean;
}

/** Injected by `vite.config.ts` / `vitest.config.ts` `define`. */
declare const __VAELSTAN_BACKEND_MODE__: string | undefined;

/**
 * Resolve a raw build-time mode value. Pure and exported so the
 * contract itself is unit-testable (the legitimate pure-function case:
 * the mapping is the public behaviour, not an implementation detail).
 */
export function resolveBackendMode(raw: string | undefined): BackendMode {
	if (raw === 'server' || raw === undefined) return 'server';
	// 'static' and every unknown value fail closed: an artifact that did
	// not declare a backend must never probe one.
	return 'static';
}

/** Capability resolved once at startup from the build-time define. */
export const capability: UiCapability = (() => {
	const raw =
		typeof __VAELSTAN_BACKEND_MODE__ !== 'undefined' ? __VAELSTAN_BACKEND_MODE__ : undefined;
	const mode = resolveBackendMode(raw);
	return { mode, hasBackend: mode === 'server' };
})();
