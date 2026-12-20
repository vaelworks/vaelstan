import type { Meta, StoryObj } from '@storybook/sveltekit';
import SwitchDemo from './SwitchDemo.svelte';

/** Switch demo wrapper with checked/disabled/size states. */
const meta = {
	title: 'Components/Switch',
	component: SwitchDemo,
	args: { checked: false, disabled: false, size: 'default' },
	argTypes: {
		checked: { control: 'boolean' },
		disabled: { control: 'boolean' },
		size: { control: 'select', options: ['default', 'sm'] }
	}
} satisfies Meta<typeof SwitchDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Unchecked switch. */
export const Unchecked: Story = {};

/** Checked switch. */
export const Checked: Story = { args: { checked: true } };

/** Small checked switch. */
export const Small: Story = { args: { checked: true, size: 'sm' } };

/** Disabled checked switch. */
export const Disabled: Story = { args: { checked: true, disabled: true } };
