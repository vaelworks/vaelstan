import type { Meta, StoryObj } from '@storybook/sveltekit';
import ButtonDemo from './ButtonDemo.svelte';

/** Button demo wrapper: one `Button` driven by the Controls panel. */
const meta = {
	title: 'Components/Button',
	component: ButtonDemo,
	args: {
		variant: 'default',
		size: 'default',
		disabled: false,
		label: 'Button'
	},
	argTypes: {
		variant: {
			control: 'select',
			options: [
				'default',
				'outline',
				'secondary',
				'ghost',
				'destructive',
				'destructive-solid',
				'link'
			]
		},
		size: {
			control: 'select',
			options: ['default', 'xs', 'sm', 'lg', 'icon', 'icon-xs', 'icon-sm', 'icon-lg']
		},
		disabled: { control: 'boolean' },
		label: { control: 'text' }
	}
} satisfies Meta<typeof ButtonDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Primary button at the default size. */
export const Default: Story = {};

/** Outline variant. */
export const Outline: Story = { args: { variant: 'outline' } };

/** Secondary variant. */
export const Secondary: Story = { args: { variant: 'secondary' } };

/** Ghost variant. */
export const Ghost: Story = { args: { variant: 'ghost' } };

/** Destructive variant. */
export const Destructive: Story = { args: { variant: 'destructive' } };

/** Destructive-solid variant (solid AlertDialog confirmation). */
export const DestructiveSolid: Story = { args: { variant: 'destructive-solid' } };

/** Link variant. */
export const Link: Story = { args: { variant: 'link' } };

/** Small size. */
export const Small: Story = { args: { size: 'sm' } };

/** Large size. */
export const Large: Story = { args: { size: 'lg' } };

/** Disabled state. */
export const Disabled: Story = { args: { disabled: true } };
