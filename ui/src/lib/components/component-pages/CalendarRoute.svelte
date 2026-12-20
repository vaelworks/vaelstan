<script lang="ts">
	import ComponentPageHeader from './ComponentPageHeader.svelte';
	import EventForm from './EventForm.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import {
		CALENDAR_VIEW_MODES,
		CHART_SLOTS,
		EVENT_TINT_PERCENT,
		addDaysYmd,
		chartSlotLabel,
		chartTokenForSlot,
		draftFromEvent,
		eventFromDraft,
		eventOccursOnYmd,
		eventsOnYmd,
		formatEventWhen,
		formatMonthYear,
		formatWeekdayShort,
		formatYmdLong,
		formatYmdShort,
		isValidYmd,
		layoutTimedEvents,
		parseChartSlot,
		rangeLabel,
		rangeStepLabel,
		sampleCalendars,
		sampleEvents,
		shiftAnchorYmd,
		shiftMonthSelection,
		timeLabel,
		todayYmd,
		visibleCalendarIdSet,
		visibleDays,
		type CalendarViewMode,
		type ChartSlot,
		type EventDraft,
		type SampleCalendar,
		type SampleCalendarEvent,
		type TimedPlacement,
		type WeekStart
	} from './calendar.js';
	import { ChevronLeft, ChevronRight, Plus } from '@lucide/svelte';
	import { tick } from 'svelte';

	interface Props {
		/** Theme value/onChange overrides (tests); default to the shell. */
		themeValue?: string;
		onThemeChange?: (value: string) => void;
	}

	let { themeValue, onThemeChange }: Props = $props();

	const WEEK_START_OPTIONS: readonly { value: WeekStart; label: string }[] = [
		{ value: 'sunday', label: 'Sunday' },
		{ value: 'monday', label: 'Monday' }
	];

	/** CSS pixels per hour on the Day timeline. */
	const HOUR_PX = 48;

	const calendars: SampleCalendar[] = sampleCalendars();
	const initialToday = todayYmd();

	let events = $state<SampleCalendarEvent[]>(sampleEvents(initialToday));
	let mode = $state<CalendarViewMode>('week');
	let weekStart = $state<WeekStart>('sunday');
	let anchorYmd = $state(initialToday);
	let selectedYmd = $state(initialToday);
	let visibleByCalendar = $state<Record<string, boolean>>(
		Object.fromEntries(calendars.map((calendar) => [calendar.id, true]))
	);
	// Per-calendar chart accent choices, kept in page memory only —
	// like the sample events themselves, they are never stored or sent.
	let accentByCalendar = $state<Record<string, ChartSlot>>(
		Object.fromEntries(calendars.map((calendar) => [calendar.id, calendar.accentSlot]))
	);
	let addOpen = $state(false);
	let sheetOpen = $state(false);
	let editingEvent = $state<SampleCalendarEvent | null>(null);
	let editingDraft = $state<EventDraft | null>(null);
	let deleteOpen = $state(false);
	let statusMessage = $state('');
	let newEventSeq = $state(0);

	const calendarById = $derived(
		new Map(calendars.map((calendar) => [calendar.id, calendar] as const))
	);
	const visibleCalendarIds = $derived(visibleCalendarIdSet(calendars, visibleByCalendar));
	const days = $derived(visibleDays(anchorYmd, mode, weekStart));
	const heading = $derived(rangeLabel(days, mode, anchorYmd));
	// Roving tabindex for the date buttons: exactly one date per view
	// is a Tab stop — the selected date when visible, else today when
	// visible, else the first visible day. Arrow keys move selection
	// and focus together (see handleDayKeyDown); event buttons keep
	// their own independent Tab stops.
	const tabStopYmd = $derived(
		days.includes(selectedYmd)
			? selectedYmd
			: days.includes(initialToday)
				? initialToday
				: (days[0] ?? selectedYmd)
	);
	let gridScrollEl = $state<HTMLElement | null>(null);
	const selectedLong = $derived(formatYmdLong(selectedYmd));
	const timezoneLabel = $derived.by(() => {
		try {
			return Intl.DateTimeFormat().resolvedOptions().timeZone || 'local time';
		} catch {
			return 'local time';
		}
	});
	const shownEventCount = $derived(
		events.filter(
			(event) =>
				visibleCalendarIds.has(event.calendarId) && days.some((ymd) => eventOccursOnYmd(event, ymd))
		).length
	);
	const addDraft = $derived<EventDraft>({
		calendarId:
			calendars.find((calendar) => visibleByCalendar[calendar.id] !== false)?.id ?? calendars[0].id,
		title: '',
		location: '',
		allDay: false,
		start: `${selectedYmd}T09:00`,
		end: `${selectedYmd}T10:00`
	});
	const nowMinute = $derived.by(() => {
		if (anchorYmd !== todayYmd()) return null;
		const now = new Date();
		return now.getHours() * 60 + now.getMinutes();
	});

	/** Events shown on one day after the calendar visibility filters. */
	function dayEvents(ymd: string): SampleCalendarEvent[] {
		return eventsOnYmd(events, ymd, visibleCalendarIds);
	}

	function calendarOf(event: SampleCalendarEvent): SampleCalendar | undefined {
		return calendarById.get(event.calendarId);
	}

	/** Theme token for a calendar's currently chosen chart accent. */
	function accentTokenFor(calendarId: string): string {
		const slot =
			accentByCalendar[calendarId] ??
			calendars.find((calendar) => calendar.id === calendarId)?.accentSlot ??
			1;
		return chartTokenForSlot(slot);
	}

	function handleAccentChange(calendarId: string, value: string): void {
		const slot = parseChartSlot(value);
		if (slot === null) return;
		accentByCalendar = { ...accentByCalendar, [calendarId]: slot };
		statusMessage = '';
	}

	/** Full-strength chart colour for a calendar (dot + tint source). */
	function accentColorFor(event: SampleCalendarEvent): string {
		return calendarOf(event) === undefined
			? 'var(--vael-accent-text)'
			: accentTokenFor(event.calendarId);
	}

	function chipStyle(event: SampleCalendarEvent): string {
		const color = accentColorFor(event);
		// Borderless tint at the contrast-safe percentage (see
		// EVENT_TINT_PERCENT): no border and no edge stroke of any
		// kind on the chip. Slot colour is carried by the tint plus
		// the small round accent dot beside the time (see eventChip).
		return `border: none; background-color: color-mix(in srgb, ${color} ${EVENT_TINT_PERCENT}%, var(--vael-bg-surface));`;
	}

	function placementStyle(placement: TimedPlacement): string {
		const top = (placement.startMinute / 1440) * 100;
		const height = ((placement.endMinute - placement.startMinute) / 1440) * 100;
		const left = (placement.column / placement.columnCount) * 100;
		const width = 100 / placement.columnCount;
		return `top: ${top}%; height: ${height}%; left: calc(${left}% + 2px); width: calc(${width}% - 4px);`;
	}

	function selectDate(ymd: string): void {
		if (isValidYmd(ymd)) selectedYmd = ymd;
	}

	function shiftRange(direction: -1 | 1): void {
		if (mode === 'month') {
			// Month steps are defined relative to the DISPLAYED month:
			// anchor and selection both become the selected day-of-month
			// clamped into the target month (see shiftMonthSelection).
			// Shifting them independently from a filler selection would
			// drift the selection out of the displayed grid entirely.
			const result = shiftMonthSelection(anchorYmd, selectedYmd, direction);
			anchorYmd = result;
			selectedYmd = result;
		} else {
			anchorYmd = shiftAnchorYmd(anchorYmd, mode, direction);
			// The selected date advances by the same step (Day ±1,
			// Week ±7, 2 Weeks/Agenda ±14), so the highlighted date,
			// the Add draft, and a later switch to Day all agree.
			selectedYmd = shiftAnchorYmd(selectedYmd, mode, direction);
		}
		statusMessage = '';
	}

	function goToday(): void {
		anchorYmd = todayYmd();
		selectedYmd = anchorYmd;
		statusMessage = '';
	}

	function handleModeChange(value: string): void {
		const next = value as CalendarViewMode;
		// Day and Agenda start at the selected date, not wherever the
		// previous view's anchor range happened to be.
		if (next === 'agenda' || next === 'day') anchorYmd = selectedYmd;
		statusMessage = '';
	}

	function showDay(ymd: string): void {
		selectDate(ymd);
		anchorYmd = ymd;
		mode = 'day';
	}

	function openEvent(event: SampleCalendarEvent): void {
		editingEvent = event;
		editingDraft = draftFromEvent(event);
		// Opening (or cancelling out of) an event never moves the
		// displayed day or the selection — a multi-day event opened
		// from its later days must not redate the Add draft to its
		// first day. Selection and anchor only move together on save.
		sheetOpen = true;
	}

	function handleAddEvent(draft: EventDraft): void {
		newEventSeq += 1;
		const event = eventFromDraft(draft, `local-event-${newEventSeq}`);
		events = [...events, event];
		visibleByCalendar = { ...visibleByCalendar, [event.calendarId]: true };
		addOpen = false;
		selectedYmd = event.start.slice(0, 10);
		anchorYmd = selectedYmd;
		statusMessage = `Event “${event.title}” added. It stays on this page only.`;
	}

	function handleSaveEvent(draft: EventDraft): void {
		if (editingEvent === null) return;
		const updated = eventFromDraft(draft, editingEvent.id);
		events = events.map((event) => (event.id === updated.id ? updated : event));
		editingEvent = updated;
		visibleByCalendar = { ...visibleByCalendar, [updated.calendarId]: true };
		// Keep selection and displayed anchor synchronized on save:
		// both move to the saved start date, so the current view
		// re-anchors around it and Day/Add agree afterwards.
		selectedYmd = updated.start.slice(0, 10);
		anchorYmd = selectedYmd;
		statusMessage = `Event “${updated.title}” updated.`;
	}

	async function confirmDeleteEvent(): Promise<void> {
		if (editingEvent === null) return;
		const title = editingEvent.title;
		events = events.filter((event) => event.id !== editingEvent?.id);
		editingEvent = null;
		editingDraft = null;
		deleteOpen = false;
		sheetOpen = false;
		statusMessage = `Event “${title}” deleted.`;
		await tick();
		document.getElementById('calendar-add-event')?.focus();
	}

	/**
	 * Arrow keys move between day buttons in any view: left/right by
	 * one day, up/down by one week. Moving past the visible range
	 * shifts the anchor so the target day becomes visible, then
	 * focus follows the selection.
	 */
	async function handleDayKeyDown(event: KeyboardEvent): Promise<void> {
		const target = (event.target as HTMLElement | null)?.closest<HTMLElement>(
			'[data-calendar-date]'
		);
		if (target === null || target === undefined) return;
		const current = target.dataset.calendarDate;
		if (current === undefined) return;
		const deltas: Record<string, number> = {
			ArrowRight: 1,
			ArrowLeft: -1,
			ArrowDown: 7,
			ArrowUp: -7
		};
		const delta = deltas[event.key];
		if (delta === undefined) return;
		event.preventDefault();
		const next = addDaysYmd(current, delta);
		selectedYmd = next;
		if (!days.includes(next)) anchorYmd = next;
		await tick();
		document.querySelector<HTMLElement>(`[data-calendar-date="${next}"]`)?.focus();
	}

	/**
	 * On narrow screens the Week/2 Weeks/Month grid scrolls
	 * horizontally inside its region. Keep the selected (or roving)
	 * day visible there — on first load and after navigation — by
	 * adjusting only that scroller's scrollLeft. The page itself is
	 * never scrolled (no scrollIntoView), so nothing jumps.
	 */
	function revealTabStopDay(): void {
		const container = gridScrollEl;
		if (container === null || container.scrollWidth <= container.clientWidth) return;
		const cell = container.querySelector<HTMLElement>(`[data-calendar-cell="${tabStopYmd}"]`);
		if (cell === null) return;
		const containerRect = container.getBoundingClientRect();
		const cellRect = cell.getBoundingClientRect();
		if (cellRect.left >= containerRect.left && cellRect.right <= containerRect.right) return;
		container.scrollLeft +=
			cellRect.left - containerRect.left - (container.clientWidth - cellRect.width) / 2;
	}

	$effect(() => {
		// Re-run whenever the visible range or the selected day moves.
		void days;
		void tabStopYmd;
		void tick().then(() => revealTabStopDay());
	});
</script>

{#snippet dayNumberButton(ymd: string, label: string, className: string)}
	<button
		type="button"
		data-calendar-date={ymd}
		tabindex={ymd === tabStopYmd ? 0 : -1}
		data-selected={ymd === selectedYmd ? 'true' : undefined}
		aria-current={ymd === initialToday ? 'date' : undefined}
		aria-label={`Select ${formatYmdLong(ymd)}${ymd === selectedYmd ? ', currently selected' : ''}`}
		class={className}
		onclick={() => selectDate(ymd)}
		onkeydown={handleDayKeyDown}
	>
		{label}
	</button>
{/snippet}

{#snippet eventChip(event: SampleCalendarEvent, compact: boolean)}
	<Button
		type="button"
		variant="ghost"
		data-event-id={event.id}
		aria-label="Open {event.title}, {formatEventWhen(event)}"
		class={compact
			? 'h-auto min-h-7 w-full justify-start px-1.5 py-0.5 text-left text-[11px] leading-4 font-medium whitespace-nowrap'
			: 'h-auto min-h-11 w-full justify-start px-2 py-1.5 text-left whitespace-normal'}
		style={chipStyle(event)}
		onclick={() => openEvent(event)}
	>
		{#if compact}
			<span class="flex min-w-0 items-center gap-1.5">
				<span
					aria-hidden="true"
					data-vael-event-accent-dot
					class="inline-block size-2 shrink-0 rounded-full"
					style="background-color: {accentColorFor(event)}"
				></span>
				<span class="truncate">
					{event.allDay ? '' : `${timeLabel(event.start)} `}{event.title}
				</span>
			</span>
		{:else}
			<span class="flex min-w-0 flex-col">
				<span
					class="flex items-center gap-1.5 text-[11px] leading-4 text-[var(--vael-text-secondary)] tabular-nums"
				>
					<span
						aria-hidden="true"
						data-vael-event-accent-dot
						class="inline-block size-2 shrink-0 rounded-full"
						style="background-color: {accentColorFor(event)}"
					></span>
					<span>{event.allDay ? 'All day' : formatEventWhen(event)}</span>
				</span>
				<span class="text-xs leading-4 font-medium wrap-anywhere">{event.title}</span>
				{#if event.location !== ''}
					<span class="truncate text-[11px] leading-4 text-[var(--vael-text-secondary)]">
						{event.location}
					</span>
				{/if}
			</span>
		{/if}
	</Button>
{/snippet}

<div data-vael-part="component-calendar" class="min-h-0 flex-1 overflow-y-auto px-4 py-4 sm:py-6">
	<div class="mx-auto w-full max-w-6xl space-y-5">
		<ComponentPageHeader
			title="Calendar"
			description="Browse days, weeks, and months, then add or edit sample events. Select a date to use it for a new event."
			{themeValue}
			{onThemeChange}
		>
			{#snippet actions()}
				<Button
					id="calendar-add-event"
					type="button"
					size="sm"
					class="h-11 min-h-11 px-3"
					onclick={() => (addOpen = true)}
				>
					<Plus aria-hidden="true" />
					Add event
				</Button>
			{/snippet}
		</ComponentPageHeader>

		<div class="space-y-1">
			<p class="text-xs leading-5 text-muted-foreground">
				Local time zone: <span class="font-medium text-[var(--vael-text-secondary)]">
					{timezoneLabel}
				</span>
				· Local sample events only — changes stay on this page and are not stored or sent.
			</p>
			<p class="max-w-2xl text-xs leading-5 text-muted-foreground">
				Times use local wall-clock readings. On daylight-saving change days, the missing or repeated
				hour is shown once by its clock reading, so an event across that hour may read an hour
				longer or shorter than it elapsed.
			</p>
		</div>

		<div class="flex flex-wrap items-center gap-2">
			<Button
				type="button"
				variant="outline"
				size="sm"
				class="h-11 min-h-11 min-w-11 px-2"
				aria-label={rangeStepLabel(mode, -1)}
				onclick={() => shiftRange(-1)}
			>
				<ChevronLeft aria-hidden="true" />
			</Button>
			<Button
				type="button"
				variant="secondary"
				size="sm"
				class="h-11 min-h-11 px-3"
				onclick={goToday}
			>
				Today
			</Button>
			<Button
				type="button"
				variant="outline"
				size="sm"
				class="h-11 min-h-11 min-w-11 px-2"
				aria-label={rangeStepLabel(mode, 1)}
				onclick={() => shiftRange(1)}
			>
				<ChevronRight aria-hidden="true" />
			</Button>
			<h2 id="calendar-range-heading" class="pl-1 text-base leading-6 font-semibold">
				{heading}
			</h2>
			<div class="flex-1"></div>
			<div class="flex items-center gap-2">
				<Label for="calendar-week-start">Week starts</Label>
				<Select.Root
					type="single"
					bind:value={weekStart}
					onValueChange={() => {
						statusMessage = '';
					}}
				>
					<Select.Trigger
						id="calendar-week-start"
						class="h-11 min-h-11 w-32"
						aria-label={`Week starts on ${weekStart === 'monday' ? 'Monday' : 'Sunday'}`}
					>
						<span class="truncate">{weekStart === 'monday' ? 'Monday' : 'Sunday'}</span>
					</Select.Trigger>
					<Select.Content>
						{#each WEEK_START_OPTIONS as option (option.value)}
							<Select.Item value={option.value} label={option.label} class="min-h-11">
								{option.label}
							</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</div>
		</div>

		<Tabs.Root
			bind:value={mode}
			onValueChange={handleModeChange}
			class="flex w-full flex-col sm:overflow-x-auto"
		>
			<Tabs.List aria-label="Calendar view" class="h-11 min-h-11 w-full max-w-none sm:w-max">
				{#each CALENDAR_VIEW_MODES as option (option.id)}
					<Tabs.Trigger
						value={option.id}
						class="min-h-11 min-w-0 px-1.5 text-xs whitespace-nowrap sm:px-3 sm:text-sm"
					>
						{option.label}
					</Tabs.Trigger>
				{/each}
			</Tabs.List>

			<div role="group" aria-labelledby="calendar-filters-label" class="mt-4 space-y-2">
				<p id="calendar-filters-label" class="text-sm leading-none font-medium">Calendars</p>
				<div class="flex flex-wrap gap-x-5 gap-y-2">
					{#each calendars as calendar (calendar.id)}
						{@const accentSlot = accentByCalendar[calendar.id] ?? calendar.accentSlot}
						<div class="flex min-h-11 flex-wrap items-center gap-2">
							<span
								aria-hidden="true"
								class="size-2.5 shrink-0 rounded-full"
								style={`background-color: ${accentTokenFor(calendar.id)};`}
							></span>
							<Switch
								id="calendar-filter-{calendar.id}"
								checked={visibleByCalendar[calendar.id] !== false}
								aria-label="Show {calendar.name} events"
								onCheckedChange={(checked) =>
									(visibleByCalendar = { ...visibleByCalendar, [calendar.id]: checked })}
							/>
							<Label for="calendar-filter-{calendar.id}">{calendar.name}</Label>
							<Select.Root
								type="single"
								value={String(accentSlot)}
								onValueChange={(value: string) => handleAccentChange(calendar.id, value)}
							>
								<Select.Trigger
									id="calendar-accent-{calendar.id}"
									class="h-11 min-h-11 w-32 px-2"
									aria-label="{calendar.name} accent: {chartSlotLabel(accentSlot)}"
								>
									<span
										aria-hidden="true"
										class="size-2.5 shrink-0 rounded-full"
										style={`background-color: ${chartTokenForSlot(accentSlot)};`}
									></span>
									<span class="truncate">{chartSlotLabel(accentSlot)}</span>
								</Select.Trigger>
								<Select.Content>
									{#each CHART_SLOTS as option (option.slot)}
										<Select.Item value={String(option.slot)} label={option.label} class="min-h-11">
											<span
												aria-hidden="true"
												class="size-2.5 shrink-0 rounded-full"
												style={`background-color: ${chartTokenForSlot(option.slot)};`}
											></span>
											{option.label}
										</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						</div>
					{/each}
				</div>
			</div>

			<div class="mt-3 space-y-1">
				<p class="text-sm text-muted-foreground">
					{shownEventCount}
					{shownEventCount === 1 ? 'event' : 'events'} shown
				</p>
				<p class="text-sm text-muted-foreground">
					Selected date:
					<span class="font-medium text-[var(--vael-text-primary)]">{selectedLong}</span>
					<span class="text-muted-foreground">— Add event uses this date.</span>
				</p>
				<p aria-live="polite" class="min-h-5 text-sm text-muted-foreground">{statusMessage}</p>
			</div>

			<Tabs.Content value={mode} class="mt-2">
				<div>
					{#if mode === 'agenda'}
						<div
							role="region"
							aria-label="Agenda for {heading}"
							class="divide-y divide-[var(--vael-border-subtle)] border border-[var(--vael-border-subtle)]"
						>
							{#each days as ymd (ymd)}
								{@const dayList = dayEvents(ymd)}
								<div class="flex flex-col gap-2 px-3 py-3 sm:flex-row sm:items-start sm:gap-5">
									{@render dayNumberButton(
										ymd,
										`${formatWeekdayShort(ymd)} ${formatYmdShort(ymd)}${ymd === initialToday ? ' (today)' : ''}`,
										`min-h-11 w-full shrink-0 rounded-none px-2 text-left text-sm font-semibold sm:w-40 ${ymd === selectedYmd ? 'bg-[var(--vael-bg-elevated)] text-[var(--vael-text-primary)] shadow-[inset_0_0_0_2px_var(--vael-focus-ring)]' : 'text-[var(--vael-text-secondary)]'} ${ymd === initialToday ? 'text-[var(--vael-accent-text)]' : ''}`
									)}
									<div class="flex min-w-0 flex-1 flex-col gap-1.5">
										{#if dayList.length === 0}
											<span class="text-sm leading-6 text-muted-foreground">No events</span>
										{:else}
											{#each dayList as event (event.id)}
												{@const calendar = calendarOf(event)}
												<Button
													type="button"
													variant="ghost"
													data-event-id={event.id}
													aria-label="Open {event.title}, {formatEventWhen(event)}"
													class="h-auto min-h-11 w-full flex-wrap justify-start gap-x-2.5 gap-y-0.5 px-2 py-1.5 text-left whitespace-normal"
													style="border: none;"
													onclick={() => openEvent(event)}
												>
													<span
														aria-hidden="true"
														class="size-2.5 shrink-0 rounded-full"
														style={`background-color: ${calendar === undefined ? 'var(--vael-accent-text)' : accentTokenFor(calendar.id)};`}
													></span>
													<span
														class="basis-full text-xs font-medium text-muted-foreground tabular-nums sm:w-36 sm:shrink-0 sm:basis-auto"
													>
														{formatEventWhen(event)}
													</span>
													<span class="min-w-0 flex-1 basis-full sm:basis-auto">
														<span class="block truncate text-sm font-medium">{event.title}</span>
														{#if event.location !== ''}
															<span class="block truncate text-xs text-muted-foreground">
																{event.location} · {calendar?.name ?? ''}
															</span>
														{/if}
													</span>
												</Button>
											{/each}
										{/if}
									</div>
								</div>
							{/each}
						</div>
					{:else if mode === 'day'}
						{@const ymd = days[0]}
						{@const allDayEvents = dayEvents(ymd).filter((event) => event.allDay)}
						{@const placements = layoutTimedEvents(dayEvents(ymd), ymd)}
						{#if allDayEvents.length > 0}
							<div class="mb-2 flex flex-col gap-1.5" aria-label="All-day events">
								{#each allDayEvents as event (event.id)}
									{@render eventChip(event, false)}
								{/each}
							</div>
						{/if}
						<div
							role="region"
							aria-label="Day timeline for {heading}"
							class="flex border border-[var(--vael-border-subtle)]"
						>
							<div
								class="relative w-12 shrink-0"
								style={`height: ${24 * HOUR_PX}px;`}
								aria-hidden="true"
							>
								{#each [0, 3, 6, 9, 12, 15, 18, 21] as hour (hour)}
									<span
										class="absolute right-2 text-[11px] text-muted-foreground tabular-nums"
										style={`top: calc(${(hour * HOUR_PX) / (24 * HOUR_PX)} * 100% - 0.45rem);`}
									>
										{String(hour).padStart(2, '0')}:00
									</span>
								{/each}
							</div>
							<div
								class="relative min-w-0 flex-1"
								style={`height: ${24 * HOUR_PX}px; background-image: linear-gradient(to bottom, var(--vael-border-subtle) 1px, transparent 1px); background-size: 100% ${HOUR_PX}px;`}
							>
								{#if nowMinute !== null}
									<div
										aria-hidden="true"
										class="absolute right-0 left-0 border-t-2 border-[var(--vael-status-danger)]"
										style={`top: ${(nowMinute / 1440) * 100}%;`}
									></div>
								{/if}
								{#each placements as placement (placement.event.id)}
									<Button
										type="button"
										variant="ghost"
										data-event-id={placement.event.id}
										aria-label="Open {placement.event.title}, {formatEventWhen(placement.event)}"
										title="{placement.event.title} · {formatEventWhen(placement.event)}"
										class="absolute block h-auto justify-start overflow-hidden p-1.5 text-left align-top whitespace-normal"
										style={`${placementStyle(placement)} ${chipStyle(placement.event)}`}
										onclick={() => openEvent(placement.event)}
									>
										<span class="block truncate text-xs leading-4 font-medium">
											{placement.event.title}
										</span>
										<span
											class="flex items-center gap-1.5 text-[11px] leading-4 text-[var(--vael-text-secondary)] tabular-nums"
										>
											<span
												aria-hidden="true"
												data-vael-event-accent-dot
												class="inline-block size-2 shrink-0 rounded-full"
												style="background-color: {accentColorFor(placement.event)}"
											></span>
											<span>
												{timeLabel(placement.event.start)} – {timeLabel(placement.event.end)}
											</span>
										</span>
										{#if placement.event.location !== ''}
											<span
												class="block truncate text-[11px] leading-4 text-[var(--vael-text-secondary)]"
											>
												{placement.event.location}
											</span>
										{/if}
									</Button>
								{/each}
								{#if placements.length === 0}
									<p class="p-3 text-sm text-muted-foreground">No timed events</p>
								{/if}
							</div>
						</div>
						<div class="mt-2">
							{@render dayNumberButton(
								ymd,
								`${formatWeekdayShort(ymd)} ${formatYmdShort(ymd)}`,
								`min-h-11 rounded-none px-3 text-sm font-medium ${ymd === selectedYmd ? 'bg-[var(--vael-bg-elevated)] shadow-[inset_0_0_0_2px_var(--vael-focus-ring)]' : ''}`
							)}
						</div>
					{:else}
						{@const columnCount = mode === 'week' ? 7 : mode === 'two-week' ? 14 : 7}
						<div
							bind:this={gridScrollEl}
							role="region"
							aria-label="{heading} — scrolls horizontally on narrow screens"
							class="overflow-x-auto"
						>
							<div
								style={`min-width: ${columnCount === 14 ? '980px' : mode === 'month' ? '640px' : '760px'};`}
							>
								<div
									class="grid grid-cols-7 border border-b-0 border-[var(--vael-border-subtle)] bg-[var(--vael-bg-elevated)]"
								>
									{#each days.slice(0, 7) as ymd (ymd)}
										<div
											class="px-2 py-1.5 text-center text-[11px] font-semibold tracking-wide text-[var(--vael-text-secondary)] uppercase"
										>
											{formatWeekdayShort(ymd)}
										</div>
									{/each}
								</div>
								<div
									class="grid grid-cols-7 gap-px border border-[var(--vael-border-subtle)] bg-[var(--vael-border-subtle)]"
								>
									{#each days as ymd (ymd)}
										{@const cellEvents = dayEvents(ymd)}
										{@const inMonth = mode !== 'month' || ymd.slice(0, 7) === anchorYmd.slice(0, 7)}
										<div
											data-calendar-cell={ymd}
											class={`flex flex-col gap-1 p-1.5 ${mode === 'month' ? 'min-h-24 sm:min-h-28' : 'min-h-36'} ${inMonth ? 'bg-[var(--vael-bg-surface)]' : 'bg-[var(--vael-bg-sunken)]'} ${ymd === selectedYmd ? 'shadow-[inset_0_0_0_2px_var(--vael-focus-ring)]' : ''}`}
										>
											<div class="flex items-center justify-between">
												{#if mode === 'month'}
													{@render dayNumberButton(
														ymd,
														String(Number(ymd.slice(8, 10))),
														`inline-flex size-8 items-center justify-center rounded-none text-xs font-semibold tabular-nums ${ymd === initialToday ? 'bg-[var(--vael-accent-solid)] text-[var(--vael-text-on-accent)]' : inMonth ? 'text-[var(--vael-text-primary)]' : 'text-muted-foreground'} ${ymd === selectedYmd && ymd !== initialToday ? 'shadow-[inset_0_0_0_2px_var(--vael-focus-ring)]' : ''}`
													)}
													{#if ymd.slice(8, 10) === '01'}
														<span class="truncate text-[10px] font-medium text-muted-foreground">
															{formatMonthYear(ymd).split(' ')[0]}
														</span>
													{/if}
												{:else}
													{@render dayNumberButton(
														ymd,
														String(Number(ymd.slice(8, 10))),
														`inline-flex min-h-11 flex-1 items-center justify-center rounded-none px-1 text-sm font-semibold tabular-nums ${ymd === initialToday ? 'text-[var(--vael-accent-text)]' : 'text-[var(--vael-text-secondary)]'} ${ymd === selectedYmd ? 'bg-[var(--vael-bg-elevated)] shadow-[inset_0_0_0_2px_var(--vael-focus-ring)]' : ''}`
													)}
												{/if}
											</div>
											{#if mode === 'month'}
												<div class="flex flex-col gap-0.5 overflow-hidden">
													{#each cellEvents.slice(0, 3) as event (event.id)}
														{@render eventChip(event, true)}
													{/each}
													{#if cellEvents.length > 3}
														<Button
															type="button"
															variant="ghost"
															class="h-auto min-h-7 justify-start px-1.5 py-0.5 text-left text-[11px] text-muted-foreground"
															aria-label="{cellEvents.length - 3} more events on {formatYmdLong(
																ymd
															)}, show day view"
															onclick={() => showDay(ymd)}
														>
															+{cellEvents.length - 3} more
														</Button>
													{/if}
												</div>
											{:else}
												<div class="flex flex-col gap-1">
													{#each cellEvents as event (event.id)}
														{@render eventChip(event, false)}
													{/each}
													{#if cellEvents.length === 0}
														<span class="px-1 text-xs text-muted-foreground">—</span>
													{/if}
												</div>
											{/if}
										</div>
									{/each}
								</div>
							</div>
						</div>
					{/if}
				</div>
			</Tabs.Content>
		</Tabs.Root>
	</div>

	<Dialog.Root bind:open={addOpen}>
		<Dialog.Content
			data-vael-part="component-add-event-dialog"
			class="max-h-[92vh] overflow-y-auto sm:max-w-lg"
		>
			<Dialog.Header>
				<Dialog.Title>Add event</Dialog.Title>
				<Dialog.Description>
					Add a local sample event on {selectedLong}. It stays on this page only.
				</Dialog.Description>
			</Dialog.Header>
			<EventForm
				idPrefix="add-event"
				{calendars}
				initial={addDraft}
				submitLabel="Add event"
				onCancel={() => (addOpen = false)}
				onSubmit={handleAddEvent}
			/>
		</Dialog.Content>
	</Dialog.Root>

	<Sheet.Root bind:open={sheetOpen}>
		<Sheet.Content
			side="right"
			showCloseButton={false}
			data-vael-part="component-event-sheet"
			class="w-[92vw] max-w-[440px] gap-0 p-0"
		>
			{#if editingEvent !== null}
				<Sheet.Header class="hairline-b shrink-0 px-4 py-3 pr-12">
					<Sheet.Title>{editingEvent.title}</Sheet.Title>
					<Sheet.Description>
						{calendarOf(editingEvent)?.name ?? 'Calendar'} · {formatEventWhen(
							editingEvent
						)}{#if editingEvent.location !== ''}
							· {editingEvent.location}{/if}
					</Sheet.Description>
				</Sheet.Header>

				<div class="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-4">
					<dl class="grid gap-x-4 gap-y-1.5 text-sm sm:grid-cols-[5.5rem_minmax(0,1fr)]">
						<dt class="text-muted-foreground">When</dt>
						<dd>
							{editingEvent.allDay
								? editingEvent.start === editingEvent.end
									? `${formatYmdLong(editingEvent.start)} (all day)`
									: `${formatYmdLong(editingEvent.start)} – ${formatYmdLong(editingEvent.end)} (all day)`
								: `${formatYmdLong(editingEvent.start.slice(0, 10))}, ${formatEventWhen(editingEvent)}`}
						</dd>
						<dt class="text-muted-foreground">Calendar</dt>
						<dd>{calendarOf(editingEvent)?.name ?? 'Calendar'}</dd>
						{#if editingEvent.location !== ''}
							<dt class="text-muted-foreground">Where</dt>
							<dd>{editingEvent.location}</dd>
						{/if}
					</dl>
					<Separator />
					{#if editingDraft !== null}
						<EventForm
							idPrefix="edit-event"
							{calendars}
							initial={editingDraft}
							submitLabel="Save event"
							onCancel={() => (sheetOpen = false)}
							onSubmit={handleSaveEvent}
						/>
					{/if}
					<Separator />
					<Button
						type="button"
						variant="destructive"
						size="sm"
						class="h-11 min-h-11 px-3"
						onclick={() => (deleteOpen = true)}
					>
						Delete event
					</Button>
				</div>

				<Sheet.Footer class="shrink-0 border-t px-4 py-3">
					<Sheet.Close>
						{#snippet child({ props })}
							<Button variant="outline" size="sm" class="h-11 min-h-11 px-3" {...props}>
								Close
							</Button>
						{/snippet}
					</Sheet.Close>
				</Sheet.Footer>
			{/if}
		</Sheet.Content>
	</Sheet.Root>

	<AlertDialog.Root bind:open={deleteOpen}>
		<AlertDialog.Content data-vael-part="component-delete-event-dialog">
			<AlertDialog.Header>
				<AlertDialog.Title>Delete this event?</AlertDialog.Title>
				<AlertDialog.Description>
					{editingEvent !== null
						? `“${editingEvent.title}” will be removed from this page.`
						: 'This event will be removed from this page.'}
					You can add it again with Add event.
				</AlertDialog.Description>
			</AlertDialog.Header>
			<AlertDialog.Footer>
				<AlertDialog.Cancel class="h-11 min-h-11">Keep event</AlertDialog.Cancel>
				<AlertDialog.Action
					variant="destructive-solid"
					class="h-11 min-h-11"
					onclick={() => void confirmDeleteEvent()}
				>
					Delete event
				</AlertDialog.Action>
			</AlertDialog.Footer>
		</AlertDialog.Content>
	</AlertDialog.Root>
</div>

<style>
	/* Forced colors remove the tinted event backgrounds (and the accent
	   dots): keep events individually distinguishable with a CanvasText
	   outline, and rely on their text labels — never colour alone. */
	@media (forced-colors: active) {
		:global([data-event-id]) {
			outline: 1px solid CanvasText;
			outline-offset: -1px;
		}
	}
</style>
