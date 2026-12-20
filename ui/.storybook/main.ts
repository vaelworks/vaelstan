import type { StorybookConfig } from '@storybook/sveltekit';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath } from 'node:url';
import type { UserConfig } from 'vite';

const libDir = fileURLToPath(new URL('../src/lib', import.meta.url));
const repoRoot = fileURLToPath(new URL('../..', import.meta.url));

/**
 * Storybook configuration for the Vaelstan Svelte 5 UI.
 *
 * Uses `@storybook/sveltekit`: `@storybook/svelte-vite` refuses a
 * SvelteKit project outright, and `@storybook/sveltekit` 11.0.7 peers
 * cleanly against SvelteKit 3 / Vite 8 / Svelte 5 here. The Vite final
 * below adds the Tailwind v4 plugin and the `#lib` alias so components
 * render identically to the app (`vite.config.ts`).
 */
const config: StorybookConfig = {
	stories: ['../src/stories/**/*.stories.@(ts|svelte)'],
	addons: ['@storybook/addon-a11y'],
	framework: {
		name: '@storybook/sveltekit',
		options: {}
	},
	viteFinal: async (config: UserConfig) => {
		config.plugins = [...(config.plugins ?? []), tailwindcss()];
		config.resolve ??= {};
		config.resolve.alias = [
			{ find: /^#lib\/(.+)\.js$/, replacement: `${libDir}/$1` },
			{ find: /^#lib\/(.*)$/, replacement: `${libDir}/$1` },
			{ find: /^\$lib\/(.+)\.js$/, replacement: `${libDir}/$1` },
			{ find: /^\$lib\/(.*)$/, replacement: `${libDir}/$1` },
			...(Array.isArray(config.resolve.alias)
				? config.resolve.alias
				: [{ find: config.resolve.alias, replacement: '' }])
		];
		config.server ??= {};
		config.server.fs ??= {};
		config.server.fs.allow = [...(config.server.fs.allow ?? []), repoRoot];
		return config;
	}
};

export default config;
