import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import tailwindcss from '@tailwindcss/vite';

// Build-time backend capability (see src/lib/capability.ts): unset and
// `server` build the server artifact; `static` builds the preview
// artifact. Anything else is a typo — fail the build loudly instead of
// shipping a silently mislabelled artifact.
const backendMode = process.env.VAELSTAN_BACKEND_MODE;
if (backendMode !== undefined && backendMode !== 'server' && backendMode !== 'static') {
	throw new Error(
		`VAELSTAN_BACKEND_MODE must be "server", "static", or unset (got "${backendMode}").`
	);
}

export default defineConfig({
	define: {
		__VAELSTAN_BACKEND_MODE__: JSON.stringify(backendMode ?? 'server')
	},
	resolve: {
		alias: [
			// yaml-language-server's browser graph imports the Node
			// `path` builtin; alias it to the browser build so the
			// schema services bundle for the browser (no fs needed).
			{ find: /^path$/, replacement: 'path-browserify' }
		]
	},
	worker: {
		format: 'es'
	},
	plugins: [
		tailwindcss(),
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			adapter: adapter({ fallback: 'index.html', strict: false })
		})
	],
	server: {
		port: 4187,
		strictPort: true,
		// The shared theme stylesheet lives in the sibling theme crate;
		// the dev server must be allowed to read it from the repo root.
		fs: {
			allow: [fileURLToPath(new URL('..', import.meta.url))]
		}
	},
	preview: {
		port: 4187,
		strictPort: true
	}
});
