<script lang="ts">
	import { Calendar } from '#lib/components/ui/calendar/index.js';
	import { RangeCalendar } from '#lib/components/ui/range-calendar/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Combobox } from '#lib/components/ui/combobox/index.js';
	import { InputOTP, InputOTPGroup, InputOTPSlot } from '#lib/components/ui/input-otp/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Slider } from '#lib/components/ui/slider/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { projectEntries } from '#lib/layouts/projects.js';
	import { CalendarDate, getLocalTimeZone, today, type DateValue } from '@internationalized/date';
	import { AlignCenter, AlignLeft, AlignRight } from '@lucide/svelte';

	const entries = projectEntries();
	const fileOptions = entries.map((entry) => ({ value: entry.path, label: entry.path }));

	// Checkbox group with a mixed-state master.
	const FILES = ['README.md', 'config/notes.json', 'src/main.ts'] as const;
	let checkedFiles = $state<Record<string, boolean>>({
		'README.md': true,
		'config/notes.json': false,
		'src/main.ts': false
	});
	const checkedCount = $derived(Object.values(checkedFiles).filter(Boolean).length);
	const masterChecked = $derived(checkedCount === FILES.length);
	const masterIndeterminate = $derived(checkedCount > 0 && checkedCount < FILES.length);
	function toggleAll(next: boolean): void {
		for (const file of FILES) checkedFiles[file] = next;
	}

	// Combobox selection status.
	let selectedFile = $state('');
	let comboboxStatus = $state('');

	// Slider preview width.
	let sliderValue = $state(40);
	const sliderPct = $derived(sliderValue);

	// Toggle group preview alignment.
	let alignment = $state('left');

	// Calendar with deterministic sample events (fixed zone and locale).
	const SAMPLE_EVENTS: Record<string, string[]> = {
		'2026-12-18': ['Sample workspace review', 'Release notes draft due'],
		'2026-12-19': ['Editor keyboard pass'],
		'2026-12-22': ['Controls freeze']
	};
	let selectedDate = $state<DateValue>(new CalendarDate(2026, 12, 18));
	const selectedEvents = $derived(
		SAMPLE_EVENTS[selectedDate.toString()] ?? ['No sample events on this date.']
	);

	// Range calendar.
	let rangeValue = $state<{ start: DateValue | undefined; end: DateValue | undefined }>({
		start: new CalendarDate(2026, 12, 18),
		end: new CalendarDate(2026, 12, 22)
	});
	const rangeText = $derived(
		rangeValue.start
			? rangeValue.end
				? `${rangeValue.start.toString()} to ${rangeValue.end.toString()}`
				: `From ${rangeValue.start.toString()}`
			: 'No range selected yet.'
	);

	// Input OTP.
	let otpValue = $state('');
</script>

<section aria-labelledby="inputs-heading" class="space-y-8">
	<div>
		<h2 id="inputs-heading" class="text-lg font-semibold">Inputs</h2>
		<p class="mt-1 max-w-2xl text-sm text-muted-foreground">
			Every control below is wired to live sample state: toggle, type, slide, and pick dates, and
			each readout updates.
		</p>
	</div>

	<section aria-labelledby="inputs-checkbox-heading" class="space-y-3">
		<h3 id="inputs-checkbox-heading" class="font-medium">Checkbox group</h3>
		<div class="space-y-2">
			<div class="flex min-h-11 items-center gap-3">
				<Checkbox
					id="demo-files-all"
					checked={masterChecked}
					indeterminate={masterIndeterminate}
					onCheckedChange={(next: boolean) => toggleAll(next)}
				/>
				<Label for="demo-files-all">All sample files</Label>
				<span class="text-sm text-muted-foreground" aria-live="polite">
					{checkedCount} of {FILES.length} selected
				</span>
			</div>
			{#each FILES as file (file)}
				<div class="flex min-h-11 items-center gap-3 pl-7">
					<Checkbox id="demo-file-{file}" bind:checked={checkedFiles[file]} aria-label={file} />
					<Label for="demo-file-{file}" class="font-mono text-[13px]">{file}</Label>
				</div>
			{/each}
		</div>
	</section>

	<section aria-labelledby="inputs-combobox-heading" class="space-y-3">
		<h3 id="inputs-combobox-heading" class="font-medium">Combobox</h3>
		<div class="max-w-sm space-y-2">
			<p class="text-sm font-medium">Choose a sample file</p>
			<Combobox
				options={fileOptions}
				bind:value={selectedFile}
				placeholder="Search sample files…"
				aria-label="Choose a sample file"
				onSelect={(option) => (comboboxStatus = `Selected: ${option.label}`)}
			/>
			<p class="text-sm text-muted-foreground" aria-live="polite">{comboboxStatus}</p>
		</div>
	</section>

	<section aria-labelledby="inputs-slider-heading" class="space-y-3">
		<h3 id="inputs-slider-heading" class="font-medium">Slider</h3>
		<div class="max-w-sm space-y-3">
			<div class="flex items-center justify-between">
				<Label for="demo-slider">Preview width</Label>
				<span class="font-mono text-sm" aria-live="polite">{sliderPct}%</span>
			</div>
			<Slider
				id="demo-slider"
				type="single"
				bind:value={sliderValue}
				max={100}
				step={1}
				aria-label="Preview width"
			/>
			<div
				class="hairline h-8 rounded-none bg-[var(--vael-accent-tint)] transition-[width] duration-150"
				style="width:{sliderPct}%"
				aria-hidden="true"
			></div>
		</div>
	</section>

	<section aria-labelledby="inputs-toggle-heading" class="space-y-3">
		<h3 id="inputs-toggle-heading" class="font-medium">Toggle group</h3>
		<div class="space-y-3">
			<ToggleGroup.Root
				type="single"
				bind:value={alignment}
				aria-label="Text alignment"
				class="justify-start"
			>
				<ToggleGroup.Item value="left" aria-label="Align left"><AlignLeft /></ToggleGroup.Item>
				<ToggleGroup.Item value="center" aria-label="Align center">
					<AlignCenter />
				</ToggleGroup.Item>
				<ToggleGroup.Item value="right" aria-label="Align right"><AlignRight /></ToggleGroup.Item>
			</ToggleGroup.Root>
			<p
				class="hairline rounded-none bg-[var(--vael-bg-sunken)] px-3 py-2 text-sm"
				style="text-align:{alignment}"
				aria-live="polite"
			>
				Preview text follows the toggle selection: {alignment}.
			</p>
		</div>
	</section>

	<section aria-labelledby="inputs-calendar-heading" class="space-y-3">
		<h3 id="inputs-calendar-heading" class="font-medium">Date picker</h3>
		<div class="flex flex-wrap gap-6">
			<Calendar
				type="single"
				bind:value={selectedDate}
				locale="en-GB"
				weekStartsOn={1}
				class="hairline rounded-none border"
			/>
			<div class="min-w-56 flex-1 space-y-2">
				<p class="text-sm" aria-live="polite">
					Selected: <span class="font-mono">{selectedDate.toString()}</span>
				</p>
				<ul class="list-disc space-y-1 pl-5 text-sm text-muted-foreground">
					{#each selectedEvents as event (event)}
						<li>{event}</li>
					{/each}
				</ul>
				<p class="text-xs text-muted-foreground">
					Sample events are fixed demo data (Europe/London week start, Monday). Today in this
					browser: {today(getLocalTimeZone()).toString()}.
				</p>
			</div>
		</div>
	</section>

	<section aria-labelledby="inputs-range-heading" class="space-y-3">
		<h3 id="inputs-range-heading" class="font-medium">Date range</h3>
		<div class="space-y-3">
			<RangeCalendar
				bind:value={rangeValue}
				locale="en-GB"
				weekStartsOn={1}
				class="hairline w-fit rounded-none border"
			/>
			<p class="text-sm" aria-live="polite">{rangeText}</p>
		</div>
	</section>

	<section aria-labelledby="inputs-otp-heading" class="space-y-3">
		<h3 id="inputs-otp-heading" class="font-medium">Input OTP</h3>
		<div class="space-y-2">
			<p class="text-sm font-medium">Six-digit code</p>
			<InputOTP maxlength={6} bind:value={otpValue} aria-label="Six digit code">
				{#snippet children({ cells })}
					<InputOTPGroup>
						{#each cells.slice(0, 3) as cell, i (i)}
							<InputOTPSlot {cell} />
						{/each}
					</InputOTPGroup>
					<InputOTPGroup>
						{#each cells.slice(3, 6) as cell, i (i + 3)}
							<InputOTPSlot {cell} />
						{/each}
					</InputOTPGroup>
				{/snippet}
			</InputOTP>
			<p class="text-sm text-muted-foreground" aria-live="polite">
				{otpValue.length === 6 ? `Code entered: ${otpValue}` : `${otpValue.length} of 6 digits`}
			</p>
		</div>
	</section>
</section>
