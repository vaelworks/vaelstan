import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { axe } from 'vitest-axe';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import CalendarRoute from '#lib/components/component-pages/CalendarRoute.svelte';
import {
	CHART_SLOTS,
	EVENT_TINT_PERCENT,
	addDaysYmd,
	chartSlotLabel,
	chartTokenForSlot,
	daysBetweenYmd,
	eventLastYmd,
	eventOccursOnYmd,
	eventsOnYmd,
	formatEventWhen,
	formatMonthYear,
	formatYmdLong,
	isValidLocalDateTime,
	isValidYmd,
	layoutTimedEvents,
	parseChartSlot,
	rangeLabel,
	rangeStepLabel,
	sampleCalendars,
	sampleEvents,
	shiftAnchorYmd,
	shiftMonthSelection,
	timedSegmentForYmd,
	todayYmd,
	validateEventDraft,
	visibleDays,
	weekStartYmd,
	type EventDraft,
	type SampleCalendarEvent
} from '#lib/components/component-pages/calendar.js';

/** Text of the "Selected date: …" line under the calendar toolbar. */
function selectedLineText(): string {
	return screen.getByText(/Add event uses this date/).closest('p')?.textContent ?? '';
}

/** Opens Add, checks the draft starts on `expectedYmd` at 09:00, closes. */
async function expectAddDraftStartsAt(expectedYmd: string): Promise<void> {
	await fireEvent.click(document.getElementById('calendar-add-event') as HTMLElement);
	const dialog = await screen.findByRole('dialog');
	expect((within(dialog).getByLabelText('Starts at') as HTMLInputElement).value).toBe(
		`${expectedYmd}T09:00`
	);
	await fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
	await vi.waitFor(() => {
		expect(document.getElementById('add-event-title')).toBeNull();
	});
}

function makeEvent(overrides: Partial<SampleCalendarEvent>): SampleCalendarEvent {
	return {
		id: 'test-event',
		calendarId: 'personal',
		title: 'Test event',
		location: '',
		allDay: false,
		start: '2026-03-28T09:00',
		end: '2026-03-28T10:00',
		...overrides
	};
}

describe('calendar date helpers', () => {
	it('adds calendar days across month, year, and DST boundaries', () => {
		// EU DST springs forward on 2026-03-29 and falls back on 2026-10-25;
		// component arithmetic must land on the next calendar date.
		expect(addDaysYmd('2026-03-28', 1)).toBe('2026-03-29');
		expect(addDaysYmd('2026-10-24', 1)).toBe('2026-10-25');
		expect(addDaysYmd('2026-01-31', 1)).toBe('2026-02-01');
		expect(addDaysYmd('2026-12-31', 1)).toBe('2027-01-01');
		expect(addDaysYmd('2026-03-01', -1)).toBe('2026-02-28');
		expect(daysBetweenYmd('2026-03-28', '2026-03-30')).toBe(2);
		expect(daysBetweenYmd('2026-10-24', '2026-10-26')).toBe(2);
	});

	it('validates real calendar dates and local datetimes', () => {
		expect(isValidYmd('2026-02-29')).toBe(false);
		expect(isValidYmd('2024-02-29')).toBe(true);
		expect(isValidYmd('2026-13-01')).toBe(false);
		expect(isValidYmd('18-12-2026')).toBe(false);
		expect(isValidLocalDateTime('2026-12-18T09:30')).toBe(true);
		expect(isValidLocalDateTime('2026-02-31T09:30')).toBe(false);
		expect(isValidLocalDateTime('2026-12-18T24:00')).toBe(false);
		expect(isValidLocalDateTime('2026-12-18 09:30')).toBe(false);
	});

	it('aligns week starts for Sunday and Monday', () => {
		// 2026-12-18 is a Friday.
		expect(weekStartYmd('2026-12-18', 'sunday')).toBe('2026-12-13');
		expect(weekStartYmd('2026-12-18', 'monday')).toBe('2026-12-14');
		expect(weekStartYmd('2026-12-13', 'sunday')).toBe('2026-12-13');
		expect(weekStartYmd('2026-12-14', 'monday')).toBe('2026-12-14');
	});

	it('builds each view range', () => {
		expect(visibleDays('2026-12-18', 'day', 'sunday')).toEqual(['2026-12-18']);
		expect(visibleDays('2026-12-18', 'week', 'monday')).toHaveLength(7);
		expect(visibleDays('2026-12-18', 'week', 'monday')[0]).toBe('2026-12-14');
		expect(visibleDays('2026-12-18', 'two-week', 'sunday')).toHaveLength(14);
		expect(visibleDays('2026-12-18', 'agenda', 'monday')[0]).toBe('2026-12-18');
		expect(visibleDays('2026-12-18', 'agenda', 'monday')).toHaveLength(14);
	});

	it('builds month grids that cover the whole month in whole weeks', () => {
		// February 2026 starts on a Sunday and has 28 days, so the
		// Sunday-start grid is exactly four whole weeks.
		const febSunday = visibleDays('2026-02-10', 'month', 'sunday');
		expect(febSunday).toHaveLength(28);
		expect(febSunday[0]).toBe('2026-02-01');
		expect(febSunday[febSunday.length - 1]).toBe('2026-02-28');

		const febMonday = visibleDays('2026-02-10', 'month', 'monday');
		expect(febMonday[0]).toBe('2026-01-26');
		expect(febMonday).toHaveLength(35);
		expect(febMonday[febMonday.length - 1]).toBe('2026-03-01');

		// August 2026 starts on a Saturday and has 31 days, so the
		// Sunday-start grid needs six rows.
		const aug = visibleDays('2026-08-15', 'month', 'sunday');
		expect(aug).toHaveLength(42);
		expect(aug[0]).toBe('2026-07-26');
	});

	it('labels ranges per view', () => {
		expect(rangeLabel(['2026-12-18'], 'day')).toBe('Friday, 18 December 2026');
		expect(rangeLabel(visibleDays('2026-12-18', 'month', 'sunday'), 'month', '2026-12-18')).toBe(
			'December 2026'
		);
		expect(rangeLabel(visibleDays('2026-12-18', 'week', 'sunday'), 'week')).toBe(
			'13 – 19 Dec 2026'
		);
		expect(rangeLabel(visibleDays('2026-12-30', 'week', 'sunday'), 'week')).toBe(
			'27 Dec 2026 – 2 Jan 2027'
		);
		expect(rangeStepLabel('day', -1)).toBe('Previous day');
		expect(rangeStepLabel('two-week', 1)).toBe('Next 2 weeks');
		expect(rangeStepLabel('month', 1)).toBe('Next month');
		expect(rangeStepLabel('agenda', -1)).toBe('Previous 14 days');
	});

	it('shifts anchors per view and clamps month ends', () => {
		expect(shiftAnchorYmd('2026-12-18', 'day', 1)).toBe('2026-12-19');
		expect(shiftAnchorYmd('2026-12-18', 'week', -1)).toBe('2026-12-11');
		expect(shiftAnchorYmd('2026-12-18', 'two-week', 1)).toBe('2027-01-01');
		expect(shiftAnchorYmd('2026-12-18', 'agenda', 1)).toBe('2027-01-01');
		expect(shiftAnchorYmd('2026-01-31', 'month', 1)).toBe('2026-02-28');
		expect(shiftAnchorYmd('2026-03-31', 'month', -1)).toBe('2026-02-28');
		expect(shiftAnchorYmd('2026-12-18', 'month', 1)).toBe('2027-01-18');
		// Leap years clamp to Feb 29, and the clamped day-of-month is
		// what the following step starts from.
		expect(shiftAnchorYmd('2024-01-31', 'month', 1)).toBe('2024-02-29');
		expect(shiftAnchorYmd('2024-02-29', 'month', 1)).toBe('2024-03-29');
		expect(shiftAnchorYmd('2024-03-31', 'month', -1)).toBe('2024-02-29');
		expect(shiftAnchorYmd('2023-01-29', 'month', 1)).toBe('2023-02-28');
	});

	it('unifies Month steps on the displayed month and selected day-of-month', () => {
		// December displayed, Nov 29 leading filler selected: Next lands
		// on Jan 29 in-month (not Dec 29), and a consecutive Next clamps
		// into February instead of drifting the selection out of the grid.
		expect(shiftMonthSelection('2026-12-18', '2026-11-29', 1)).toBe('2027-01-29');
		expect(shiftMonthSelection('2027-01-29', '2027-01-29', 1)).toBe('2027-02-28');
		expect(shiftMonthSelection('2027-02-28', '2027-02-28', -1)).toBe('2027-01-28');
		expect(shiftMonthSelection('2027-01-28', '2027-01-28', -1)).toBe('2026-12-28');
		// Leading filler, Prev: December displayed, Nov 29 selected →
		// November displayed with Nov 29 in-month.
		expect(shiftMonthSelection('2026-12-18', '2026-11-29', -1)).toBe('2026-11-29');
		// Trailing filler (Jan 2 in the December grid): Next re-enters
		// January on Jan 2 in-month; Prev goes to Nov 2.
		expect(shiftMonthSelection('2026-12-18', '2027-01-02', 1)).toBe('2027-01-02');
		expect(shiftMonthSelection('2026-12-18', '2027-01-02', -1)).toBe('2026-11-02');
		// Ordinary in-month selection uses its own day-of-month.
		expect(shiftMonthSelection('2026-12-18', '2026-12-05', 1)).toBe('2027-01-05');
		// Leap clamping and year rollover.
		expect(shiftMonthSelection('2024-01-15', '2024-01-31', 1)).toBe('2024-02-29');
		expect(shiftMonthSelection('2024-02-29', '2024-02-29', -1)).toBe('2024-01-29');
		expect(shiftMonthSelection('2026-12-18', '2026-12-31', 1)).toBe('2027-01-31');
		expect(shiftMonthSelection('2027-01-31', '2027-01-31', -1)).toBe('2026-12-31');
	});
});

describe('calendar event occupancy and layout', () => {
	it('places all-day multi-day events on every spanned date', () => {
		const event = makeEvent({ allDay: true, start: '2026-12-18', end: '2026-12-20' });
		expect(eventOccursOnYmd(event, '2026-12-17')).toBe(false);
		expect(eventOccursOnYmd(event, '2026-12-18')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-20')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-21')).toBe(false);
		expect(eventLastYmd(event)).toBe('2026-12-20');
	});

	it('places cross-midnight timed events on both dates', () => {
		const event = makeEvent({ start: '2026-12-18T23:00', end: '2026-12-19T01:00' });
		expect(eventOccursOnYmd(event, '2026-12-18')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-19')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-20')).toBe(false);
		expect(timedSegmentForYmd(event, '2026-12-18')).toEqual({ startMinute: 1380, endMinute: 1440 });
		expect(timedSegmentForYmd(event, '2026-12-19')).toEqual({ startMinute: 0, endMinute: 60 });
	});

	it('treats a midnight end as ending the previous day', () => {
		const event = makeEvent({ start: '2026-12-18T20:00', end: '2026-12-19T00:00' });
		expect(eventLastYmd(event)).toBe('2026-12-18');
		expect(eventOccursOnYmd(event, '2026-12-18')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-19')).toBe(false);
		expect(timedSegmentForYmd(event, '2026-12-18')).toEqual({ startMinute: 1200, endMinute: 1440 });
		// Occupancy is exclusive at midnight, but the label names the
		// actual end date and time.
		expect(formatEventWhen(event)).toBe('18 Dec 20:00 – 19 Dec 00:00');
	});

	it('labels a multi-day event ending at midnight by its actual end date', () => {
		const event = makeEvent({ start: '2026-12-18T23:00', end: '2026-12-20T00:00' });
		// Occupies the 18th and 19th only…
		expect(eventLastYmd(event)).toBe('2026-12-19');
		expect(eventOccursOnYmd(event, '2026-12-19')).toBe(true);
		expect(eventOccursOnYmd(event, '2026-12-20')).toBe(false);
		// …but the label ends at the real end: 20 Dec 00:00.
		expect(formatEventWhen(event)).toBe('18 Dec 23:00 – 20 Dec 00:00');
	});

	it('orders all-day events before timed events on a day', () => {
		const timed = makeEvent({
			id: 'timed',
			title: 'Timed',
			start: '2026-12-18T09:00',
			end: '2026-12-18T10:00'
		});
		const allDay = makeEvent({
			id: 'all-day',
			title: 'All day',
			allDay: true,
			start: '2026-12-18',
			end: '2026-12-18'
		});
		const early = makeEvent({
			id: 'early',
			title: 'Early',
			start: '2026-12-18T07:00',
			end: '2026-12-18T08:00'
		});
		expect(eventsOnYmd([timed, early, allDay], '2026-12-18').map((e) => e.id)).toEqual([
			'all-day',
			'early',
			'timed'
		]);
		const onlyPersonal = eventsOnYmd([timed, allDay], '2026-12-18', new Set(['workshop']));
		expect(onlyPersonal).toEqual([]);
	});

	it('lays overlapping timed events side by side in columns', () => {
		const a = makeEvent({
			id: 'a',
			title: 'A',
			start: '2026-12-18T09:00',
			end: '2026-12-18T10:30'
		});
		const b = makeEvent({
			id: 'b',
			title: 'B',
			start: '2026-12-18T09:30',
			end: '2026-12-18T11:00'
		});
		const c = makeEvent({
			id: 'c',
			title: 'C',
			start: '2026-12-18T10:30',
			end: '2026-12-18T11:30'
		});
		const d = makeEvent({
			id: 'd',
			title: 'D',
			start: '2026-12-18T13:00',
			end: '2026-12-18T14:00'
		});
		const placements = layoutTimedEvents([d, c, b, a], '2026-12-18');
		const byId = new Map(placements.map((p) => [p.event.id, p]));
		// A and B overlap; C starts exactly when A ends but B runs to
		// 11:00, so C shares the cluster in A's freed column.
		expect(byId.get('a')).toMatchObject({ column: 0, columnCount: 2 });
		expect(byId.get('b')).toMatchObject({ column: 1, columnCount: 2 });
		expect(byId.get('c')).toMatchObject({ column: 0, columnCount: 2 });
		// D is its own cluster at full width.
		expect(byId.get('d')).toMatchObject({ column: 0, columnCount: 1 });
	});

	it('labels event times for same-day, cross-day, and all-day events', () => {
		expect(formatEventWhen(makeEvent({ start: '2026-12-18T09:30', end: '2026-12-18T11:00' }))).toBe(
			'09:30 – 11:00'
		);
		expect(formatEventWhen(makeEvent({ start: '2026-12-18T23:00', end: '2026-12-19T01:00' }))).toBe(
			'18 Dec 23:00 – 19 Dec 01:00'
		);
		expect(
			formatEventWhen(makeEvent({ allDay: true, start: '2026-12-18', end: '2026-12-20' }))
		).toBe('All day · 18 Dec – 20 Dec 2026');
	});

	it('keeps America/New_York DST boundaries on the right calendar dates', () => {
		// Meaningful only with TZ=America/New_York (the recheck runs the
		// file that way); under any other zone the US transition dates
		// are ordinary 24-hour days and this test passes trivially.
		const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
		if (zone !== 'America/New_York') return;
		const dayHours = (ymd: string): number => {
			const [y, m, d] = ymd.split('-').map(Number);
			const start = new Date(y, m - 1, d).getTime();
			const next = new Date(y, m - 1, d + 1).getTime();
			return (next - start) / 3_600_000;
		};
		// US DST 2026: springs forward Sun 8 Mar, falls back Sun 1 Nov.
		expect(dayHours('2026-03-07')).toBe(24);
		expect(dayHours('2026-03-08')).toBe(23);
		expect(dayHours('2026-10-31')).toBe(24);
		expect(dayHours('2026-11-01')).toBe(25);
		// Component arithmetic still lands on the next calendar date.
		expect(addDaysYmd('2026-03-07', 1)).toBe('2026-03-08');
		expect(addDaysYmd('2026-03-08', 1)).toBe('2026-03-09');
		expect(addDaysYmd('2026-10-31', 1)).toBe('2026-11-01');
		expect(addDaysYmd('2026-11-01', 1)).toBe('2026-11-02');
		expect(visibleDays('2026-03-08', 'week', 'sunday')[0]).toBe('2026-03-08');
		expect(visibleDays('2026-11-01', 'week', 'sunday')[0]).toBe('2026-11-01');
		// Wall-clock segments on the transition days: the spring gap
		// hour still has timeline space, and the repeated fall hour
		// maps to one wall segment (documented limitation).
		const spring = makeEvent({ start: '2026-03-08T01:30', end: '2026-03-08T03:30' });
		expect(timedSegmentForYmd(spring, '2026-03-08')).toEqual({ startMinute: 90, endMinute: 210 });
		const fall = makeEvent({ start: '2026-11-01T00:30', end: '2026-11-01T01:30' });
		expect(timedSegmentForYmd(fall, '2026-11-01')).toEqual({ startMinute: 30, endMinute: 90 });
		// All-day events on transition days exist exactly once.
		const allDay = makeEvent({ allDay: true, start: '2026-03-08', end: '2026-03-08' });
		expect(eventOccursOnYmd(allDay, '2026-03-08')).toBe(true);
		expect(eventOccursOnYmd(allDay, '2026-03-07')).toBe(false);
	});
});

describe('calendar sample data and draft validation', () => {
	const calendars = sampleCalendars();

	function draft(overrides: Partial<EventDraft>): EventDraft {
		return {
			calendarId: 'personal',
			title: 'A title',
			location: '',
			allDay: false,
			start: '2026-12-18T09:00',
			end: '2026-12-18T10:00',
			...overrides
		};
	}

	it('anchors synthetic events around the given today', () => {
		const events = sampleEvents('2026-12-18');
		expect(events.length).toBeGreaterThanOrEqual(10);
		expect(events.some((e) => e.allDay && e.start === '2026-12-16' && e.end === '2026-12-18')).toBe(
			true
		);
		expect(events.some((e) => e.end === '2026-12-23T01:00')).toBe(true);
		expect(events.every((e) => calendars.some((c) => c.id === e.calendarId))).toBe(true);
		// Sample ids stay unique.
		expect(new Set(events.map((e) => e.id)).size).toBe(events.length);
	});

	it('maps chart slots to theme tokens and parses select values at the boundary', () => {
		expect(CHART_SLOTS.map((option) => option.slot)).toEqual([1, 2, 3, 4, 5]);
		expect(new Set(CHART_SLOTS.map((option) => option.label)).size).toBe(5);
		for (const option of CHART_SLOTS) {
			expect(chartTokenForSlot(option.slot)).toBe(`var(--vael-chart-${option.slot})`);
			expect(chartSlotLabel(option.slot)).toBe(option.label);
			expect(parseChartSlot(String(option.slot))).toBe(option.slot);
		}
		expect(parseChartSlot('0')).toBeNull();
		expect(parseChartSlot('6')).toBeNull();
		expect(parseChartSlot('amber')).toBeNull();
		expect(parseChartSlot('')).toBeNull();
		expect(EVENT_TINT_PERCENT).toBeGreaterThan(0);
		expect(EVENT_TINT_PERCENT).toBeLessThanOrEqual(50);
	});

	it('keeps primary and secondary event text at 4.5:1+ on the tint in all 52 themes x 5 slots', () => {
		// Regression for the extension-pack contrast review: at a 24% tint
		// the secondary time/location text fell below 4.5:1 in 42
		// theme/slot combinations. The tint percentage is now a
		// contrast-derived budget (see EVENT_TINT_PERCENT); this test
		// recomputes the real rendered mix (chart colour at
		// EVENT_TINT_PERCENT over --vael-bg-surface, channels rounded to
		// bytes as browsers paint) for every shipped theme from the
		// committed token JSON, so a future token or percentage change
		// that breaks the contract fails here.
		function luminance(hex: string): number {
			const channels = [0, 2, 4].map((i) => parseInt(hex.slice(1 + i, 3 + i), 16) / 255);
			const linear = channels.map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
			return 0.2126 * (linear[0] ?? 0) + 0.7152 * (linear[1] ?? 0) + 0.0722 * (linear[2] ?? 0);
		}
		function contrast(a: string, b: string): number {
			const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
			return ((hi ?? 0) + 0.05) / ((lo ?? 0) + 0.05);
		}
		function mixOverSurface(color: string, surface: string): string {
			const channel = (hex: string, i: number): number =>
				parseInt(hex.slice(1 + i * 2, 3 + i * 2), 16);
			const part = (i: number): string =>
				Math.round(
					channel(color, i) * (EVENT_TINT_PERCENT / 100) +
						channel(surface, i) * (1 - EVENT_TINT_PERCENT / 100)
				)
					.toString(16)
					.padStart(2, '0');
			return `#${part(0)}${part(1)}${part(2)}`;
		}
		interface ThemeFile {
			id: string;
			tokens: Record<string, string>;
		}
		const builtins = join(process.cwd(), '../vaelstan-themes/src/builtins');
		const loadThemes = (dir: string, keep: (f: string) => boolean): ThemeFile[] =>
			readdirSync(dir)
				.filter(keep)
				.map((f) => JSON.parse(readFileSync(join(dir, f), 'utf8')) as ThemeFile);
		const allThemes = [
			...loadThemes(builtins, (f) => f.endsWith('.json') && !f.startsWith('picker')),
			...loadThemes(join(builtins, 'pack'), (f) => f.endsWith('.json'))
		];
		expect(allThemes).toHaveLength(52);
		const failures: string[] = [];
		for (const theme of allThemes) {
			const surface = theme.tokens['--vael-bg-surface'] ?? '';
			const slotColors = CHART_SLOTS.map(
				(option) => theme.tokens[`--vael-chart-${option.slot}`] ?? ''
			);
			// Slot identity floor: the five chart colours differ from each
			// other and every tint differs from the bare surface.
			expect(new Set(slotColors).size, `${theme.id} chart slots distinct`).toBe(5);
			for (const option of CHART_SLOTS) {
				const tint = mixOverSurface(theme.tokens[`--vael-chart-${option.slot}`] ?? '', surface);
				expect(tint, `${theme.id} slot ${option.slot} tint differs from surface`).not.toBe(
					surface.toLowerCase()
				);
				for (const textToken of ['--vael-text-primary', '--vael-text-secondary'] as const) {
					const ratio = contrast(theme.tokens[textToken] ?? '', tint);
					if (ratio < 4.5)
						failures.push(`${theme.id} slot ${option.slot} ${textToken}: ${ratio.toFixed(2)}`);
				}
			}
		}
		expect(failures).toEqual([]);
	});

	it('gives sample calendars distinct default accent slots', () => {
		expect(calendars.map((calendar) => calendar.accentSlot)).toEqual([1, 2, 5]);
		expect(new Set(calendars.map((calendar) => calendar.accentSlot)).size).toBe(3);
	});

	it('accepts valid timed and all-day drafts', () => {
		expect(validateEventDraft(draft({}), calendars)).toEqual({});
		expect(
			validateEventDraft(draft({ allDay: true, start: '2026-12-18', end: '2026-12-18' }), calendars)
		).toEqual({});
	});

	it('reports plain field errors for invalid drafts', () => {
		expect(validateEventDraft(draft({ title: '   ' }), calendars).title).toBe(
			'Give the event a title.'
		);
		expect(validateEventDraft(draft({ calendarId: 'nope' }), calendars).calendarId).toBe(
			'Choose a calendar.'
		);
		expect(validateEventDraft(draft({ end: '2026-12-18T09:00' }), calendars).end).toBe(
			'End must be after the start.'
		);
		expect(validateEventDraft(draft({ end: '2026-12-18T08:00' }), calendars).end).toBe(
			'End must be after the start.'
		);
		expect(validateEventDraft(draft({ start: '2026-02-31T09:00' }), calendars).start).toBe(
			'Enter a valid start date and time.'
		);
		expect(
			validateEventDraft(draft({ allDay: true, start: '2026-12-20', end: '2026-12-18' }), calendars)
				.end
		).toBe('End date must be on or after the start date.');
	});
});

describe('calendar component page', () => {
	beforeEach(() => {
		localStorage.clear();
	});
	afterEach(() => {
		cleanup();
		localStorage.clear();
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
	});

	it('shows the labelled local calendar with timezone and week view', () => {
		render(CalendarRoute);
		expect(screen.getByRole('heading', { name: 'Calendar', level: 1 })).toBeTruthy();
		expect(screen.getByText(/Local time zone:/)).toBeTruthy();
		expect(screen.getByText(/wall-clock readings/)).toBeTruthy();
		expect(screen.getByText(/daylight-saving change days/)).toBeTruthy();
		expect(screen.getByText(/Local sample events only/)).toBeTruthy();
		const today = todayYmd();
		const expected = rangeLabel(visibleDays(today, 'week', 'sunday'), 'week');
		expect(screen.getByRole('heading', { name: expected, level: 2 })).toBeTruthy();
		for (const label of ['Day', 'Week', '2 Weeks', 'Month', 'Agenda']) {
			expect(screen.getByRole('tab', { name: label })).toBeTruthy();
		}
		expect(screen.getByRole('tab', { name: 'Week' }).getAttribute('aria-selected')).toBe('true');
		expect(screen.getByRole('button', { name: 'Previous week' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Next week' })).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Today' })).toBeTruthy();
	});

	it('navigates ranges and switches views with per-view labels', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		await fireEvent.click(screen.getByRole('button', { name: 'Next week' }));
		const nextWeek = rangeLabel(visibleDays(addDaysYmd(today, 7), 'week', 'sunday'), 'week');
		expect(screen.getByRole('heading', { name: nextWeek, level: 2 })).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: 'Today' }));
		expect(
			screen.getByRole('heading', {
				name: rangeLabel(visibleDays(today, 'week', 'sunday'), 'week'),
				level: 2
			})
		).toBeTruthy();

		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		expect(
			screen.getByRole('heading', {
				name: rangeLabel(visibleDays(today, 'month', 'sunday'), 'month', today),
				level: 2
			})
		).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Next month' })).toBeTruthy();

		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([today], 'day'), level: 2 })
		).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Next day' })).toBeTruthy();

		await fireEvent.click(screen.getByRole('tab', { name: '2 Weeks' }));
		expect(screen.getByRole('button', { name: 'Previous 2 weeks' })).toBeTruthy();
	});

	it('changes the week range when the week start changes', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		await fireEvent.click(screen.getByRole('combobox', { name: /Week starts on Sunday/ }));
		// Bits Select items commit on pointerup, not click.
		const monday = await screen.findByRole('option', { name: 'Monday' });
		await fireEvent.pointerDown(monday);
		await fireEvent.pointerUp(monday);
		expect(
			screen.getByRole('heading', {
				name: rangeLabel(visibleDays(today, 'week', 'monday'), 'week'),
				level: 2
			})
		).toBeTruthy();
	});

	it('filters calendars and selects dates from Agenda', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const plusTwo = addDaysYmd(today, 2);
		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		expect(screen.getByRole('button', { name: /Open Binding workshop/ })).toBeTruthy();

		// Hiding the Workshop calendar removes its events everywhere.
		await fireEvent.click(screen.getByRole('switch', { name: 'Show Workshop events' }));
		expect(screen.queryByRole('button', { name: /Open Binding workshop/ })).toBeNull();
		await fireEvent.click(screen.getByRole('switch', { name: 'Show Workshop events' }));
		expect(screen.getByRole('button', { name: /Open Binding workshop/ })).toBeTruthy();

		const dayButton = document.querySelector<HTMLElement>(`[data-calendar-date="${plusTwo}"]`);
		expect(dayButton).toBeTruthy();
		await fireEvent.click(dayButton as HTMLElement);
		// The selected-date line names the clicked local date.
		const line = screen.getByText(/Add event uses this date/);
		expect(line.closest('p')?.textContent).toContain(`Selected date: ${formatYmdLong(plusTwo)}`);
	});

	it('adds an event locally after inline validation focuses the first error', async () => {
		const fetchFn = vi.fn(async () => {
			throw new Error('component pages must not fetch');
		});
		vi.stubGlobal('fetch', fetchFn);
		render(CalendarRoute);
		const today = todayYmd();
		const plusTwo = addDaysYmd(today, 2);
		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${plusTwo}"]`) as HTMLElement
		);

		await fireEvent.click(screen.getByRole('button', { name: 'Add event' }));
		const dialog = await screen.findByRole('dialog');
		const scoped = within(dialog);
		const title = scoped.getByLabelText('Title') as HTMLInputElement;
		// The draft starts on the selected date at 09:00.
		expect((scoped.getByLabelText('Starts at') as HTMLInputElement).value).toBe(`${plusTwo}T09:00`);

		await fireEvent.click(scoped.getByRole('button', { name: 'Add event' }));
		expect(scoped.getByText('Give the event a title.')).toBeTruthy();
		expect(title.getAttribute('aria-invalid')).toBe('true');
		expect(document.activeElement).toBe(title);

		await fireEvent.input(title, { target: { value: 'Evening harbour note' } });
		await fireEvent.click(scoped.getByRole('button', { name: 'Add event' }));

		expect(await screen.findByText(/Event “Evening harbour note” added/)).toBeTruthy();
		expect(screen.getByRole('button', { name: /Open Evening harbour note/ })).toBeTruthy();
		expect(fetchFn).not.toHaveBeenCalled();
		let stored = '';
		for (let index = 0; index < localStorage.length; index += 1) {
			const key = localStorage.key(index);
			if (key !== null) stored += `${key} ${localStorage.getItem(key) ?? ''}`;
		}
		expect(stored).not.toContain('Evening harbour note');
	});

	it('edits and deletes an event from its sheet behind confirmation', async () => {
		render(CalendarRoute);
		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		await fireEvent.click(screen.getByRole('button', { name: /Open Renew library books/ }));

		const sheet = document.querySelector('[data-vael-part="component-event-sheet"]');
		expect(sheet).toBeTruthy();
		const scoped = within(sheet as HTMLElement);
		const title = scoped.getByLabelText('Title') as HTMLInputElement;
		expect(title.value).toBe('Renew library books');

		await fireEvent.input(title, { target: { value: 'Renew harbour books' } });
		await fireEvent.click(scoped.getByRole('button', { name: 'Save event' }));
		expect(await screen.findByText(/Event “Renew harbour books” updated/)).toBeTruthy();
		expect(scoped.getByText('Renew harbour books')).toBeTruthy();

		await fireEvent.click(scoped.getByRole('button', { name: 'Delete event' }));
		const dialog = await screen.findByRole('alertdialog');
		expect(within(dialog).getByRole('heading', { name: 'Delete this event?' })).toBeTruthy();
		await fireEvent.click(within(dialog).getByRole('button', { name: 'Keep event' }));
		expect(scoped.getByLabelText('Title')).toBeTruthy();

		await fireEvent.click(scoped.getByRole('button', { name: 'Delete event' }));
		const confirm = await screen.findByRole('alertdialog');
		await fireEvent.click(within(confirm).getByRole('button', { name: 'Delete event' }));
		expect(await screen.findByText(/Event “Renew harbour books” deleted/)).toBeTruthy();
		expect(screen.queryByRole('button', { name: /Open Renew harbour books/ })).toBeNull();
	});

	it('lays overlapping events side by side in the Day timeline', async () => {
		const { container } = render(CalendarRoute);
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		for (let step = 0; step < 3; step += 1) {
			await fireEvent.click(screen.getByRole('button', { name: 'Next day' }));
		}
		expect(screen.getByRole('button', { name: /Open Tool library induction/ })).toBeTruthy();
		expect(screen.getByRole('button', { name: /Open Portfolio review/ })).toBeTruthy();
		const first = container.querySelector<HTMLElement>('[data-event-id="tool-library-induction"]');
		const second = container.querySelector<HTMLElement>('[data-event-id="portfolio-review"]');
		expect(first?.style.width).toContain('50%');
		expect(second?.style.width).toContain('50%');
		expect(first?.style.left).not.toBe(second?.style.left);
	});

	it('moves date selection with arrow keys and keeps focus on the day', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const tomorrow = addDaysYmd(today, 1);
		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		const todayButton = document.querySelector<HTMLElement>(
			`[data-calendar-date="${today}"]`
		) as HTMLElement;
		todayButton.focus();
		await fireEvent.keyDown(todayButton, { key: 'ArrowRight' });
		const tomorrowButton = document.querySelector<HTMLElement>(
			`[data-calendar-date="${tomorrow}"]`
		);
		expect(document.activeElement).toBe(tomorrowButton);
		expect(tomorrowButton?.getAttribute('data-selected')).toBe('true');

		await fireEvent.keyDown(tomorrowButton as HTMLElement, { key: 'ArrowDown' });
		const plusWeekButton = document.querySelector<HTMLElement>(
			`[data-calendar-date="${addDaysYmd(today, 8)}"]`
		);
		// The target stays in the same month grid here unless the
		// 8th day rolls into the next month's grid spill; either way
		// selection moved by a week from tomorrow.
		expect(plusWeekButton?.getAttribute('data-selected')).toBe(
			plusWeekButton === null ? null : 'true'
		);
	});

	it('collapses extra month events behind a more button that opens the day', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const plusThree = addDaysYmd(today, 3);
		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${plusThree}"]`) as HTMLElement
		);
		// Two events already fall on that day; add two more locally.
		for (const title of ['Extra harbour note', 'Second harbour note']) {
			// By id: a just-closed dialog can still be mounted during
			// its exit transition with its own Add event button.
			await fireEvent.click(document.getElementById('calendar-add-event') as HTMLElement);
			const dialog = await screen.findByRole('dialog');
			const scoped = within(dialog);
			await fireEvent.input(scoped.getByLabelText('Title'), { target: { value: title } });
			await fireEvent.click(scoped.getByRole('button', { name: 'Add event' }));
			expect(await screen.findByText(new RegExp(`Event “${title}” added`))).toBeTruthy();
		}

		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		const more = screen.getByRole('button', {
			name: new RegExp(`more events on ${formatYmdLong(plusThree)}, show day view`)
		});
		expect(more.textContent).toContain('+1 more');
		await fireEvent.click(more);
		expect(
			screen.getByRole('heading', { name: rangeLabel([plusThree], 'day'), level: 2 })
		).toBeTruthy();
		expect(screen.getByRole('button', { name: /Open Extra harbour note/ })).toBeTruthy();
	});

	it('opens Day at the Week-selected date and Add follows Day navigation', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const weekGrid = visibleDays(today, 'week', 'sunday');
		const plusTwo = weekGrid.find((ymd) => ymd !== today) ?? weekGrid[0];
		const plusThree = addDaysYmd(plusTwo, 1);
		// Select a non-anchor date in the Week grid, then switch to Day:
		// Day must open on the selected date, not on today/anchor.
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${plusTwo}"]`) as HTMLElement
		);
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plusTwo], 'day'), level: 2 })
		).toBeTruthy();

		// Day prev/next moves the selected date too, so Add starts there.
		await fireEvent.click(screen.getByRole('button', { name: 'Next day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plusThree], 'day'), level: 2 })
		).toBeTruthy();
		await fireEvent.click(document.getElementById('calendar-add-event') as HTMLElement);
		const dialog = await screen.findByRole('dialog');
		const scoped = within(dialog);
		expect((scoped.getByLabelText('Starts at') as HTMLInputElement).value).toBe(
			`${plusThree}T09:00`
		);
		await fireEvent.click(scoped.getByRole('button', { name: 'Cancel' }));
		await vi.waitFor(() => {
			expect(document.getElementById('add-event-title')).toBeNull();
		});

		await fireEvent.click(screen.getByRole('button', { name: 'Previous day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plusTwo], 'day'), level: 2 })
		).toBeTruthy();
	});

	it('opens Day at a Month-selected date and Previous day updates the Add draft', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const grid = visibleDays(today, 'month', 'sunday');
		const target = grid.find((ymd) => ymd !== today) ?? grid[0];
		const previous = addDaysYmd(target, -1);
		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${target}"]`) as HTMLElement
		);
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([target], 'day'), level: 2 })
		).toBeTruthy();

		await fireEvent.click(screen.getByRole('button', { name: 'Previous day' }));
		await fireEvent.click(document.getElementById('calendar-add-event') as HTMLElement);
		const dialog = await screen.findByRole('dialog');
		expect((within(dialog).getByLabelText('Starts at') as HTMLInputElement).value).toBe(
			`${previous}T09:00`
		);
	});

	it('keeps exactly one date tab stop and arrows across the month boundary', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		const dateButtons = (): HTMLElement[] => [
			...document.querySelectorAll<HTMLElement>('[data-calendar-date]')
		];
		const stops = (): HTMLElement[] =>
			dateButtons().filter((el) => el.getAttribute('tabindex') === '0');
		expect(stops()).toHaveLength(1);
		expect(stops()[0].dataset.calendarDate).toBe(today);
		expect(
			dateButtons().every(
				(el) => el.dataset.calendarDate === today || el.getAttribute('tabindex') === '-1'
			)
		).toBe(true);
		// Event buttons stay independently tabbable (no roving-off).
		const chip = document.querySelector('[data-event-id="renew-library-books"]');
		expect(chip?.getAttribute('tabindex')).toBeNull();

		const grid = visibleDays(today, 'month', 'sunday');
		const last = grid[grid.length - 1];
		const nextYmd = addDaysYmd(last, 1);
		const lastButton = document.querySelector<HTMLElement>(
			`[data-calendar-date="${last}"]`
		) as HTMLElement;
		lastButton.focus();
		await fireEvent.keyDown(lastButton, { key: 'ArrowRight' });
		expect((document.activeElement as HTMLElement).dataset.calendarDate).toBe(nextYmd);
		expect(stops()).toHaveLength(1);
		expect(stops()[0].dataset.calendarDate).toBe(nextYmd);
		expect(screen.getByRole('heading', { name: formatMonthYear(nextYmd), level: 2 })).toBeTruthy();

		// …and back across the boundary.
		const nextButton = document.querySelector<HTMLElement>(
			`[data-calendar-date="${nextYmd}"]`
		) as HTMLElement;
		await fireEvent.keyDown(nextButton, { key: 'ArrowLeft' });
		expect((document.activeElement as HTMLElement).dataset.calendarDate).toBe(last);
	});

	it('does not yank focus back after an immediate Tab or close from a failed submit', async () => {
		render(CalendarRoute);
		await fireEvent.click(document.getElementById('calendar-add-event') as HTMLElement);
		const dialog = await screen.findByRole('dialog');
		const scoped = within(dialog);
		const title = scoped.getByLabelText('Title') as HTMLInputElement;
		await fireEvent.click(scoped.getByRole('button', { name: 'Add event' }));
		expect(scoped.getByText('Give the event a title.')).toBeTruthy();
		expect(document.activeElement).toBe(title);

		// Simulate the browser Tab outcome (jsdom has no tab order):
		// focus moves on, and nothing pending may pull it back.
		const calendarTrigger = scoped.getByRole('combobox', { name: /Calendar:/ });
		calendarTrigger.focus();
		await new Promise((resolve) => setTimeout(resolve, 80));
		expect(document.activeElement).toBe(calendarTrigger);

		// Closing right after another failed submit unmounts the form;
		// the stale focus attempt must not resurrect the title field.
		await fireEvent.click(scoped.getByRole('button', { name: 'Add event' }));
		expect(document.activeElement).toBe(title);
		await fireEvent.click(scoped.getByRole('button', { name: 'Cancel' }));
		await vi.waitFor(() => {
			expect(document.getElementById('add-event-title')).toBeNull();
		});
		expect(document.activeElement).not.toBe(title);
	});

	it('advances the selected date with Week navigation and agrees in Day/Add', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const plusWeek = addDaysYmd(today, 7);

		await fireEvent.click(screen.getByRole('button', { name: 'Next week' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(plusWeek)}`);
		const highlighted = document.querySelector<HTMLElement>(`[data-calendar-date="${plusWeek}"]`);
		expect(highlighted?.getAttribute('data-selected')).toBe('true');
		expect(highlighted?.getAttribute('tabindex')).toBe('0');

		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plusWeek], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(plusWeek);

		await fireEvent.click(screen.getByRole('tab', { name: 'Week' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Previous week' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(today)}`);
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([today], 'day'), level: 2 })
		).toBeTruthy();
	});

	it('advances the selected date with 2 Weeks and Agenda navigation', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const plus14 = addDaysYmd(today, 14);

		await fireEvent.click(screen.getByRole('tab', { name: '2 Weeks' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Next 2 weeks' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(plus14)}`);
		expect(
			document
				.querySelector<HTMLElement>(`[data-calendar-date="${plus14}"]`)
				?.getAttribute('data-selected')
		).toBe('true');
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plus14], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(plus14);

		await fireEvent.click(screen.getByRole('tab', { name: '2 Weeks' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Previous 2 weeks' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(today)}`);

		// Reset via Today before the Agenda segment.
		await fireEvent.click(screen.getByRole('button', { name: 'Today' }));
		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Next 14 days' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(plus14)}`);
		expect(
			document
				.querySelector<HTMLElement>(`[data-calendar-date="${plus14}"]`)
				?.getAttribute('data-selected')
		).toBe('true');
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([plus14], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(plus14);

		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Previous 14 days' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(today)}`);
	});

	it('unifies Month navigation from a leading filler across consecutive steps', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const grid = visibleDays(today, 'month', 'sunday');
		const filler =
			grid.find((ymd) => ymd.slice(0, 7) !== today.slice(0, 7)) ?? grid[grid.length - 1];
		// Month steps are relative to the DISPLAYED month (the anchor,
		// still on today when the Month tab is entered) using the
		// selected day-of-month, clamped into the target month. Both
		// anchor and selection become that one date — so from a Nov 29
		// filler in the December grid, Next is Jan 29 in-month (not
		// Dec 29), the next Next clamps to Feb 28, and Prev walks back
		// Jan 28 → Dec 28, always highlighted inside the heading month.
		const janDate = shiftMonthSelection(today, filler, 1);
		const febDate = shiftMonthSelection(janDate, janDate, 1);
		const janBack = shiftMonthSelection(febDate, febDate, -1);
		const decBack = shiftMonthSelection(janBack, janBack, -1);

		async function expectMonthStep(expected: string): Promise<void> {
			expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(expected)}`);
			expect(
				screen.getByRole('heading', { name: formatMonthYear(expected), level: 2 })
			).toBeTruthy();
			const button = document.querySelector<HTMLElement>(`[data-calendar-date="${expected}"]`);
			expect(button).toBeTruthy();
			expect(button?.getAttribute('data-selected')).toBe('true');
			expect(button?.getAttribute('tabindex')).toBe('0');
			const stops = [...document.querySelectorAll('[data-calendar-date]')].filter(
				(el) => el.getAttribute('tabindex') === '0'
			);
			expect(stops).toHaveLength(1);
			expect(stops[0]?.getAttribute('data-calendar-date')).toBe(expected);
		}

		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${filler}"]`) as HTMLElement
		);
		await fireEvent.click(screen.getByRole('button', { name: 'Next month' }));
		await expectMonthStep(janDate);
		await fireEvent.click(screen.getByRole('button', { name: 'Next month' }));
		await expectMonthStep(febDate);
		await fireEvent.click(screen.getByRole('button', { name: 'Previous month' }));
		await expectMonthStep(janBack);
		await fireEvent.click(screen.getByRole('button', { name: 'Previous month' }));
		await expectMonthStep(decBack);

		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([decBack], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(decBack);
	});

	it('unifies Month navigation from the last grid day', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const grid = visibleDays(today, 'month', 'sunday');
		const last = grid[grid.length - 1];
		const expected = shiftMonthSelection(today, last, 1);
		const expectedBack = shiftMonthSelection(expected, expected, -1);

		await fireEvent.click(screen.getByRole('tab', { name: 'Month' }));
		await fireEvent.click(
			document.querySelector<HTMLElement>(`[data-calendar-date="${last}"]`) as HTMLElement
		);
		await fireEvent.click(screen.getByRole('button', { name: 'Next month' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(expected)}`);
		expect(screen.getByRole('heading', { name: formatMonthYear(expected), level: 2 })).toBeTruthy();
		const button = document.querySelector<HTMLElement>(`[data-calendar-date="${expected}"]`);
		expect(button?.getAttribute('data-selected')).toBe('true');
		expect(button?.getAttribute('tabindex')).toBe('0');

		await fireEvent.click(screen.getByRole('button', { name: 'Previous month' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(expectedBack)}`);
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([expectedBack], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(expectedBack);
	});

	it('preserves selection on event open/cancel and syncs both on save', async () => {
		render(CalendarRoute);
		const today = todayYmd();
		const eventStart = addDaysYmd(today, -2);
		const savedStart = addDaysYmd(today, 3);
		const savedEnd = addDaysYmd(today, 4);

		await fireEvent.click(screen.getByRole('tab', { name: 'Agenda' }));
		const openButton = screen.getByRole('button', {
			name: /Open Harbour light exhibition prep/
		});
		await fireEvent.click(openButton);
		let sheet = document.querySelector('[data-vael-part="component-event-sheet"]') as HTMLElement;
		expect(sheet).toBeTruthy();
		// Opening the multi-day event (which starts two days ago) must
		// not move the selected/displayed day to its first day.
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(today)}`);
		expect((within(sheet).getByLabelText('Start date') as HTMLInputElement).value).toBe(eventStart);

		await fireEvent.click(within(sheet).getByRole('button', { name: 'Close' }));
		await vi.waitFor(() => {
			expect(document.querySelector('[data-vael-part="component-event-sheet"]')).toBeNull();
		});
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(today)}`);

		// Reopen, move the all-day range, save: selection and the
		// displayed anchor move together to the saved start.
		await fireEvent.click(
			screen.getByRole('button', { name: /Open Harbour light exhibition prep/ })
		);
		sheet = document.querySelector('[data-vael-part="component-event-sheet"]') as HTMLElement;
		const scoped = within(sheet);
		await fireEvent.input(scoped.getByLabelText('Start date'), {
			target: { value: savedStart }
		});
		await fireEvent.input(scoped.getByLabelText('End date'), { target: { value: savedEnd } });
		await fireEvent.click(scoped.getByRole('button', { name: 'Save event' }));
		expect(selectedLineText()).toContain(`Selected date: ${formatYmdLong(savedStart)}`);
		await fireEvent.click(scoped.getByRole('button', { name: 'Close' }));
		await vi.waitFor(() => {
			expect(document.querySelector('[data-vael-part="component-event-sheet"]')).toBeNull();
		});
		// Agenda now starts on the saved date with it selected…
		const firstAgendaDay = document.querySelector<HTMLElement>('[data-calendar-date]');
		expect(firstAgendaDay?.dataset.calendarDate).toBe(savedStart);
		expect(firstAgendaDay?.getAttribute('data-selected')).toBe('true');
		// …and Day agrees.
		await fireEvent.click(screen.getByRole('tab', { name: 'Day' }));
		expect(
			screen.getByRole('heading', { name: rangeLabel([savedStart], 'day'), level: 2 })
		).toBeTruthy();
		await expectAddDraftStartsAt(savedStart);
	});

	it('changes a calendar accent in memory and retints its events only', async () => {
		render(CalendarRoute);
		const chipStyle = (eventId: string): string =>
			document.querySelector(`[data-event-id="${eventId}"]`)?.getAttribute('style') ?? '';

		// Defaults: Personal on chart-1, others untouched.
		expect(chipStyle('renew-library-books')).toContain('var(--vael-chart-1)');
		expect(chipStyle('renew-library-books')).toContain(`${EVENT_TINT_PERCENT}%`);
		// Regression (visual signoff): chips are borderless with no edge
		// stroke of any kind — no border and no inset-shadow bar. Slot
		// colour rides on the tint plus the round accent dot beside
		// the time, never on an edge bar.
		for (const chip of document.querySelectorAll('[data-event-id]')) {
			const style = chip.getAttribute('style') ?? '';
			expect(style).not.toContain('inset');
			expect(style).not.toContain('box-shadow');
			expect((chip as HTMLElement).style.borderTopStyle).toBe('none');
			expect(chip.querySelector('[data-vael-event-accent-dot]')).toBeTruthy();
		}
		expect(
			document
				.querySelector('[data-event-id="renew-library-books"] [data-vael-event-accent-dot]')
				?.getAttribute('style')
		).toContain('var(--vael-chart-1)');
		expect(screen.getByRole('combobox', { name: /Personal accent:/ }).textContent).toContain(
			'Accent 1'
		);
		expect(screen.getByRole('combobox', { name: /Reading group accent:/ }).textContent).toContain(
			'Accent 2'
		);
		expect(screen.getByRole('combobox', { name: /Workshop accent:/ }).textContent).toContain(
			'Accent 5'
		);

		async function chooseAccent(calendarName: string, label: string): Promise<void> {
			await fireEvent.click(
				screen.getByRole('combobox', { name: new RegExp(`${calendarName} accent:`) })
			);
			// Bits Select items commit on pointerup, not click.
			const option = await screen.findByRole('option', { name: label });
			await fireEvent.pointerDown(option);
			await fireEvent.pointerUp(option);
		}

		await chooseAccent('Personal', 'Accent 4');
		expect(screen.getByRole('combobox', { name: /Personal accent:/ }).textContent).toContain(
			'Accent 4'
		);
		expect(chipStyle('renew-library-books')).toContain('var(--vael-chart-4)');
		// The filter dot follows the same choice…
		const filterDot = document
			.getElementById('calendar-filter-personal')
			?.parentElement?.querySelector('span');
		expect(filterDot?.getAttribute('style')).toContain('var(--vael-chart-4)');
		// …while the other calendars keep their accents.
		expect(screen.getByRole('combobox', { name: /Reading group accent:/ }).textContent).toContain(
			'Accent 2'
		);
		expect(screen.getByRole('combobox', { name: /Workshop accent:/ }).textContent).toContain(
			'Accent 5'
		);

		// Sharing another calendar's slot is allowed and consistent.
		await chooseAccent('Personal', 'Accent 5');
		expect(chipStyle('renew-library-books')).toContain('var(--vael-chart-5)');

		// Changing the accent while hidden applies when shown again.
		await fireEvent.click(screen.getByRole('switch', { name: 'Show Personal events' }));
		expect(document.querySelector('[data-event-id="renew-library-books"]')).toBeNull();
		await chooseAccent('Personal', 'Accent 3');
		await fireEvent.click(screen.getByRole('switch', { name: 'Show Personal events' }));
		expect(chipStyle('renew-library-books')).toContain('var(--vael-chart-3)');
		expect(screen.getByRole('combobox', { name: /Personal accent:/ }).textContent).toContain(
			'Accent 3'
		);

		// In-memory only: nothing about the choice reaches storage.
		let stored = '';
		for (let index = 0; index < localStorage.length; index += 1) {
			const key = localStorage.key(index);
			if (key !== null) stored += `${key} ${localStorage.getItem(key) ?? ''}`;
		}
		expect(stored).not.toContain('var(--vael-chart-');
		expect(stored).not.toContain('Accent 3');
	});

	it('has no axe violations', async () => {
		const { container } = render(CalendarRoute);
		expect((await axe(container)).violations).toEqual([]);
	});
});
