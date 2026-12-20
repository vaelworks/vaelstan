import type { Meta, StoryObj } from '@storybook/sveltekit';
import TabsDemo from './TabsDemo.svelte';

/** Tabs demo wrapper with three panels and a straight-underline indicator. */
const meta = {
	title: 'Components/Tabs',
	component: TabsDemo,
	args: { variant: 'line' },
	argTypes: {
		variant: { control: 'select', options: ['line', 'default'] }
	}
} satisfies Meta<typeof TabsDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Horizontal straight-underline tabs (line variant). */
export const LineUnderline: Story = {};

/** Default (filled list) tabs. */
export const Default: Story = { args: { variant: 'default' } };
