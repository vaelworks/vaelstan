<script lang="ts">
	import type { EditorPaletteTokens } from '#lib/editor/theme.js';

	interface Props {
		/** Token colours to render: palette hex values, or the follow var() set. */
		tokens: EditorPaletteTokens;
	}

	let { tokens }: Props = $props();

	const openBrace = '{';
	const closeBrace = '}';
</script>

<!--
	Live syntax-colour sample rendered with the exact tokens the
	engines use: keys, strings, numbers, literals, comments,
	punctuation, the active line, a selection, and the gutter.
	Presented as an image for assistive tech; the colours are in
	the token spans (`data-editor-token`) for inspection.
-->
<div
	data-vael-part="editor-palette-sample"
	role="img"
	aria-label="Editor syntax colour sample"
	class="flex overflow-hidden rounded-none border font-mono text-[11px] leading-5"
	style="background-color: {tokens.background}; color: {tokens.foreground}"
>
	<div
		aria-hidden="true"
		class="w-8 shrink-0 py-1.5 text-right select-none"
		style="background-color: {tokens.gutterBackground}; color: {tokens.gutterForeground}"
	>
		<div class="pr-2" style="color: {tokens.foreground}">1</div>
		<div class="pr-2">2</div>
		<div class="pr-2">3</div>
	</div>
	<div class="min-w-0 flex-1 py-1.5">
		<div
			class="px-2"
			data-editor-active-line="true"
			style="background-color: {tokens.activeLineBackground}"
		>
			<span data-editor-token="property" style="color: {tokens.property}">name</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				:&nbsp;
			</span><span
				data-editor-token="string"
				style="background-color: {tokens.selectionBackground}; color: {tokens.string}"
			>
				fieldnotes
			</span><span data-editor-token="comment" style="color: {tokens.comment}">&nbsp;# sample</span>
		</div>
		<div class="px-2">
			<span data-editor-token="punctuation" style="color: {tokens.punctuation}">
				{openBrace}
			</span><span data-editor-token="property" style="color: {tokens.property}">"name"</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				:&nbsp;
			</span><span data-editor-token="string" style="color: {tokens.string}">"notes"</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				,&nbsp;
			</span><span data-editor-token="property" style="color: {tokens.property}">"count"</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				:&nbsp;
			</span><span data-editor-token="number" style="color: {tokens.number}">3</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				{closeBrace}
			</span>
		</div>
		<div class="px-2">
			<span data-editor-token="property" style="color: {tokens.property}">open</span><span
				data-editor-token="punctuation"
				style="color: {tokens.punctuation}"
			>
				:&nbsp;
			</span><span data-editor-token="literal" style="color: {tokens.literal}">true</span>
		</div>
	</div>
</div>
