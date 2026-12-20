import type { Meta, StoryObj } from '@storybook/sveltekit';
import CardDemo from './CardDemo.svelte';

/** Card demo: surface with header, action, content, and footer. */
const meta = {
	title: 'Components/Card',
	component: CardDemo
} satisfies Meta<typeof CardDemo>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Card surface with header/content/footer. */
export const Default: Story = {};
