import type { Meta, StoryObj } from '@storybook/sveltekit';
import InputDemo from './InputDemo.svelte';

/** Input demo wrapper: labelled `Input` with placeholder/disabled/invalid states. */
const meta = {
	title: 'Components/Input',
	component: InputDemo,
	args: {
		label: 'Name',
		placeholder: 'Enter text',
		disabled: false,
		invalid: false,
		value: ''
	},
	argTypes: {
		label: { control: 'text' },
		placeholder: { control: 'text' },
		disabled: { control: 'boolean' },
		invalid: { control: 'boolean' },
		value: { control: 'text' }
	}
} satisfies Meta<typeof InputDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Default input with placeholder. */
export const Default: Story = {};

/** Input with a value. */
export const WithValue: Story = { args: { value: 'Vaelstan' } };

/** Disabled input. */
export const Disabled: Story = { args: { disabled: true, value: 'Disabled' } };

/** Invalid input (`aria-invalid`) with an error message. */
export const Invalid: Story = { args: { invalid: true, value: 'not-an-email' } };
