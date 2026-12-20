import type { Meta, StoryObj } from '@storybook/sveltekit';
import CheckboxDemo from './CheckboxDemo.svelte';

/** Checkbox demo wrapper with checked/disabled/indeterminate states. */
const meta = {
	title: 'Components/Checkbox',
	component: CheckboxDemo,
	args: { checked: false, disabled: false, indeterminate: false },
	argTypes: {
		checked: { control: 'boolean' },
		disabled: { control: 'boolean' },
		indeterminate: { control: 'boolean' }
	}
} satisfies Meta<typeof CheckboxDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Unchecked checkbox. */
export const Unchecked: Story = {};

/** Checked checkbox. */
export const Checked: Story = { args: { checked: true } };

/** Indeterminate checkbox. */
export const Indeterminate: Story = { args: { indeterminate: true } };

/** Disabled checked checkbox. */
export const Disabled: Story = { args: { checked: true, disabled: true } };
