import type { Meta, StoryObj } from '@storybook/sveltekit';
import BadgeDemo from './BadgeDemo.svelte';

/** Badge demo wrapper: one `Badge` driven by the Controls panel. */
const meta = {
	title: 'Components/Badge',
	component: BadgeDemo,
	args: { variant: 'default', label: 'Badge' },
	argTypes: {
		variant: {
			control: 'select',
			options: ['default', 'secondary', 'destructive', 'outline', 'ghost', 'link']
		},
		label: { control: 'text' }
	}
} satisfies Meta<typeof BadgeDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Primary badge. */
export const Default: Story = {};

/** Secondary badge. */
export const Secondary: Story = { args: { variant: 'secondary' } };

/** Destructive badge. */
export const Destructive: Story = { args: { variant: 'destructive' } };

/** Outline badge. */
export const Outline: Story = { args: { variant: 'outline' } };

/** Ghost badge. */
export const Ghost: Story = { args: { variant: 'ghost' } };

/** Link badge. */
export const Link: Story = { args: { variant: 'link' } };
