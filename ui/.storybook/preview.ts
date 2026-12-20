import type { Preview } from '@storybook/svelte';
import pickerData from '../../vaelstan-themes/src/builtins/picker-extended.json';

// Generated Vaelstan theme sheets first (the single colour source; never
// duplicated or hand-edited here), then the app stylesheet so Tailwind v4
// utilities, the `--vael-*` token mapping, density/motion rules, and the
// straight 0px-border base layer render identically to the application.
import '../../vaelstan-themes/src/builtins/generated.css';
import '../../vaelstan-themes/src/builtins/pack.css';
import '../src/app.css';

type PickerTheme = {
	id: string;
	label: string;
	mode: string | null;
};

type PickerData = {
	themes: PickerTheme[];
	prepaintModes: Record<string, string>;
};

const picker = pickerData as unknown as PickerData;

/** Toolbar theme items: `System` first, then the 52 shared themes. */
const themeItems = picker.themes.map((theme) => ({
	value: theme.id,
	title: theme.label
}));

const modeByThemeId: Record<string, string> = Object.fromEntries(
	picker.themes
		.filter((theme) => theme.mode !== null)
		.map((theme) => [theme.id, theme.mode as string])
);
for (const [id, mode] of Object.entries(picker.prepaintModes)) {
	modeByThemeId[id] ??= mode;
}

/** Apply the toolbar globals to `<html>` exactly as `lib/theme.ts` does. */
function applyGlobals(globals: {
	vaelTheme?: string;
	vaelDensity?: string;
	vaelMotion?: string;
}): void {
	const root = document.documentElement;
	const theme = globals.vaelTheme ?? 'system';
	if (theme === 'system') {
		root.removeAttribute('data-vael-theme');
		root.removeAttribute('data-theme');
	} else {
		root.setAttribute('data-vael-theme', theme);
		root.setAttribute('data-theme', modeByThemeId[theme] ?? 'dark');
	}
	root.setAttribute('data-vael-density', globals.vaelDensity ?? 'comfortable');
	root.setAttribute('data-vael-motion', globals.vaelMotion ?? 'normal');
}

const preview: Preview = {
	globalTypes: {
		vaelTheme: {
			description: 'Vaelstan theme (system is a preference, never a theme ID)',
			defaultValue: 'system',
			toolbar: {
				title: 'Theme',
				icon: 'paintbrush',
				items: themeItems,
				dynamicTitle: true
			}
		},
		vaelDensity: {
			description: 'Personal density',
			defaultValue: 'comfortable',
			toolbar: {
				title: 'Density',
				icon: 'list',
				items: [
					{ value: 'comfortable', title: 'Comfortable' },
					{ value: 'compact', title: 'Compact' }
				],
				dynamicTitle: true
			}
		},
		vaelMotion: {
			description: 'Personal motion',
			defaultValue: 'normal',
			toolbar: {
				title: 'Motion',
				icon: 'play',
				items: [
					{ value: 'normal', title: 'Normal' },
					{ value: 'reduced', title: 'Reduced' }
				],
				dynamicTitle: true
			}
		}
	},
	decorators: [
		(story, context) => {
			applyGlobals(context.globals as Parameters<typeof applyGlobals>[0]);
			return story();
		}
	],
	parameters: {
		controls: {
			matchers: {
				color: /(background|color)$/i,
				date: /Date$/i
			}
		},
		layout: 'padded',
		a11y: {
			test: 'todo'
		}
	}
};

export default preview;
