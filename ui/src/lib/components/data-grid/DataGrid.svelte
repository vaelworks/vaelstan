<script lang="ts" generics="Row">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Pagination from '#lib/components/ui/pagination/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Slider } from '#lib/components/ui/slider/index.js';
	import * as Table from '#lib/components/ui/table/index.js';
	import { ArrowDown, ArrowUp, ArrowUpDown, Columns3 } from '@lucide/svelte';
	import { onMount, tick } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import {
		DATA_GRID_FALLBACK_VIEWPORT_HEIGHT,
		DATA_GRID_ROW_HEIGHTS,
		clampColumnWidth,
		clampPage,
		formatRowCount,
		nextSort,
		pageSlice,
		scrollTopForIndex,
		sortRows,
		toggleSelectedId,
		virtualWindow,
		type DataGridColumn,
		type DataGridDensity,
		type DataGridMode,
		type DataGridSort
	} from './data-grid.js';

	interface Props {
		/** Accessible name of the grid, announced with its row/column counts. */
		label: string;
		/** Typed column definitions in display order. */
		columns: readonly DataGridColumn<Row>[];
		/** Rows after the caller's filtering; the grid owns sorting/paging. */
		rows: readonly Row[];
		/** Stable unique row identity used for selection and focus retention. */
		getRowId: (row: Row) => string;
		/** Human-readable row name for checkbox labels. Defaults to the row id. */
		rowLabel?: (row: Row) => string;
		/** `virtual` mounts a bounded window; `paged` mounts one page. */
		mode?: DataGridMode;
		/** Row density; `compact` is the default. */
		density?: DataGridDensity;
		/** Rows per page in paged mode. */
		pageSize?: number;
		/** Selected row ids. Keyed by id, so stable across sort/filter/page. */
		selectedIds?: Set<string>;
		/** Show a loading row instead of data (caller owns fetching). */
		loading?: boolean;
		/** Message shown when filtering leaves no rows. */
		emptyMessage?: string;
	}

	let {
		label,
		columns,
		rows,
		getRowId,
		rowLabel,
		mode = $bindable('virtual'),
		density = $bindable('compact'),
		pageSize = $bindable(25),
		selectedIds = $bindable(new Set<string>()),
		loading = false,
		emptyMessage = 'No rows match the current filters.'
	}: Props = $props();

	const PAGE_SIZE_OPTIONS: readonly { value: string; label: string }[] = [
		{ value: '10', label: '10' },
		{ value: '25', label: '25' },
		{ value: '50', label: '50' },
		{ value: '100', label: '100' }
	];

	let sort = $state<DataGridSort | null>(null);
	let page = $state(1);
	let scrollTop = $state(0);
	let viewportHeight = $state(0);
	let scrollerEl = $state<HTMLDivElement | null>(null);
	let activeRowIndex = $state(0);
	/** Active cell column, where 0 is the selection column. */
	let activeColumnIndex = $state(0);
	// Focus bookkeeping for roving-tabindex sync (not reactive state):
	// whether focus is currently inside the scroller, and whether the
	// focused cell was unmounted (focus lost to <body>) so the next
	// rendered tab stop should regain focus. Deliberately separate:
	// moving focus to a control outside the grid clears the first
	// without setting the second, so sync never steals focus back.
	let focusInsideGrid = false;
	let pendingFocusRestore = false;
	let columnsOpen = $state(false);

	// Column widths/visibility start from the column definitions. The
	// definitions are expected to be stable for the grid's lifetime (the
	// demo builds them once); later props changes are the caller's job.
	// svelte-ignore state_referenced_locally
	let columnWidths = $state<Record<string, number>>(
		Object.fromEntries(columns.map((column) => [column.id, column.width]))
	);
	let hiddenColumnIds = $state<Set<string>>(new Set());

	const rowHeight = $derived(DATA_GRID_ROW_HEIGHTS[density]);
	const visibleColumns = $derived(columns.filter((column) => !hiddenColumnIds.has(column.id)));
	const columnCount = $derived(visibleColumns.length + 1);
	const sortedRows = $derived.by(() => {
		const activeSort = sort;
		if (activeSort === null) return [...rows];
		const column = columns.find((candidate) => candidate.id === activeSort.columnId);
		return column === undefined ? [...rows] : sortRows(rows, column, activeSort.direction);
	});
	const total = $derived(sortedRows.length);
	const effectiveViewportHeight = $derived(
		viewportHeight > 0 ? viewportHeight : DATA_GRID_FALLBACK_VIEWPORT_HEIGHT
	);
	const window = $derived(
		virtualWindow({
			scrollTop,
			viewportHeight,
			rowHeight,
			total: mode === 'virtual' ? total : 0
		})
	);
	const paged = $derived(pageSlice(sortedRows, page, pageSize));

	/** Rows actually mounted, with their absolute index in `sortedRows`. */
	const displayed = $derived(
		mode === 'virtual'
			? sortedRows
					.slice(window.startIndex, window.endIndex)
					.map((row, offset) => ({ row, index: window.startIndex + offset }))
			: paged.rows.map((row, offset) => ({
					row,
					index: (paged.page - 1) * pageSize + offset
				}))
	);
	/**
	 * Row carrying the single `tabindex=0` stop: the active row when it
	 * is mounted, otherwise the nearest mounted edge row. Deriving it
	 * (rather than trusting `activeRowIndex` alone) keeps exactly one
	 * tab stop in the DOM even in the frame before the sync effect
	 * below re-anchors `activeRowIndex` after a page, window, filter,
	 * sort, or density change unmounts the previously active row.
	 */
	const tabStopIndex = $derived.by(() => {
		const first = displayed[0]?.index;
		const last = displayed[displayed.length - 1]?.index;
		if (first === undefined || last === undefined) return -1;
		return Math.min(Math.max(activeRowIndex, first), last);
	});
	const displayedIds = $derived(displayed.map((entry) => getRowId(entry.row)));
	const displayedSelectedCount = $derived(displayedIds.filter((id) => selectedIds.has(id)).length);
	const allDisplayedSelected = $derived(
		displayedIds.length > 0 && displayedSelectedCount === displayedIds.length
	);
	const someDisplayedSelected = $derived(displayedSelectedCount > 0 && !allDisplayedSelected);

	const sortAnnouncement = $derived.by(() => {
		const activeSort = sort;
		if (activeSort === null) return `${formatRowCount(total)} rows`;
		const column = columns.find((candidate) => candidate.id === activeSort.columnId);
		const direction = activeSort.direction === 'asc' ? 'ascending' : 'descending';
		return `${formatRowCount(total)} rows, sorted by ${column?.header ?? activeSort.columnId} ${direction}`;
	});

	// Keep the bound page inside the valid range after filtering shrinks
	// the list; `pageSlice` already displays the clamped page.
	$effect(() => {
		if (page !== paged.page) page = paged.page;
	});

	// A new row set or sort starts the view at the first row: scroll and
	// the active cell reset so focus and content agree. Keyboard
	// navigation does not change `rows` or `sort`, so this never fights it.
	$effect(() => {
		void rows;
		void sort;
		void mode;
		activeRowIndex = 0;
		activeColumnIndex = 0;
		scrollTop = 0;
		if (scrollerEl !== null) scrollerEl.scrollTop = 0;
		page = 1;
	});

	/** Focus the cell for a row id + column, if it is currently mounted. */
	function focusCell(rowIndex: number, columnIndex: number): void {
		const row = sortedRows[rowIndex];
		if (row === undefined || scrollerEl === null) return;
		const column = Math.min(Math.max(0, columnIndex), Math.max(0, columnCount - 1));
		const cellKey = `${getRowId(row)}:${column}`;
		const escapedKey =
			typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
				? CSS.escape(cellKey)
				: cellKey.replaceAll(':', '\\:');
		scrollerEl.querySelector<HTMLElement>(`[data-grid-cell="${escapedKey}"]`)?.focus();
	}

	// Synchronize the roving active row with whatever is mounted after
	// paging, virtual scrolling, filtering, sorting, or a density change
	// (which changes the virtual window). When the active row falls
	// outside the mounted window it is re-anchored to the nearest edge;
	// `tabStopIndex` already kept one tab stop in the DOM meanwhile.
	// Focus is restored only when it was inside the grid and its cell
	// unmounted (focus lost to <body>, recorded in `handleGridFocusOut`)
	// or when the active row was unmounted under a still-inside focus —
	// never when focus sits on a control outside the grid.
	$effect(() => {
		void displayed;
		void density;
		const first = displayed[0]?.index;
		const last = displayed[displayed.length - 1]?.index;
		if (first === undefined || last === undefined) return;
		const restore = pendingFocusRestore;
		pendingFocusRestore = false;
		const clamped = Math.min(Math.max(activeRowIndex, first), last);
		const needsSync = clamped !== activeRowIndex;
		if (needsSync) activeRowIndex = clamped;
		// Restore only when focus was lost to <body> (cell unmounted) or
		// is still inside the scroller while the active row moved out.
		// If a control outside the grid now holds focus, never steal it.
		const activeEl =
			typeof document === 'undefined' ? null : (document.activeElement as HTMLElement | null);
		const focusLostToBody = activeEl === null || activeEl === document.body;
		const focusStillInside =
			focusInsideGrid && activeEl !== null && scrollerEl?.contains(activeEl) === true;
		if (
			(restore && focusLostToBody) ||
			(needsSync && focusStillInside) ||
			(needsSync && focusInsideGrid && focusLostToBody)
		) {
			const target = clamped;
			const column = activeColumnIndex;
			void tick().then(() => focusCell(target, column));
		}
	});

	function handleGridFocusIn(): void {
		focusInsideGrid = true;
	}

	function handleGridFocusOut(event: FocusEvent): void {
		const next = event.relatedTarget as Node | null;
		if (next !== null && scrollerEl !== null && scrollerEl.contains(next)) return;
		focusInsideGrid = false;
		// Focus went nowhere (relatedTarget null): the focused cell was
		// unmounted under it. Remember to restore to the new tab stop;
		// a real move to another control or element must not be stolen.
		if (next === null) pendingFocusRestore = true;
	}

	function columnWidth(column: DataGridColumn<Row>): number {
		return clampColumnWidth(
			columnWidths[column.id] ?? column.width,
			column.minWidth,
			column.maxWidth
		);
	}

	function setColumnWidth(column: DataGridColumn<Row>, width: number): void {
		columnWidths = {
			...columnWidths,
			[column.id]: clampColumnWidth(width, column.minWidth, column.maxWidth)
		};
	}

	function setColumnVisible(column: DataGridColumn<Row>, visible: boolean): void {
		const next = new SvelteSet(hiddenColumnIds);
		if (visible) {
			next.delete(column.id);
		} else {
			// Never hide the last visible column: an empty grid is useless.
			if (visibleColumns.length <= 1) return;
			next.add(column.id);
		}
		hiddenColumnIds = next;
		activeColumnIndex = Math.min(
			activeColumnIndex,
			Math.max(0, next.size === 0 ? columns.length : visibleColumns.length)
		);
	}

	function toggleSort(column: DataGridColumn<Row>): void {
		if (column.sortable === false) return;
		sort = nextSort(sort, column.id);
	}

	function toggleRowSelected(id: string): void {
		selectedIds = toggleSelectedId(selectedIds, id);
	}

	function toggleDisplayedSelected(checked: boolean): void {
		const next = new SvelteSet(selectedIds);
		for (const id of displayedIds) {
			if (checked) {
				next.add(id);
			} else {
				next.delete(id);
			}
		}
		selectedIds = next;
	}

	function sortStateFor(
		column: DataGridColumn<Row>
	): 'ascending' | 'descending' | 'none' | undefined {
		if (column.sortable === false) return undefined;
		if (sort === null || sort.columnId !== column.id) return 'none';
		return sort.direction === 'asc' ? 'ascending' : 'descending';
	}

	function cellText(row: Row, column: DataGridColumn<Row>): string {
		return column.format !== undefined ? column.format(row) : `${column.value(row)}`;
	}

	/** Move the roving active cell, keeping its row mounted and focused. */
	async function moveActiveCell(nextRowIndex: number, nextColumnIndex: number): Promise<void> {
		const clampedRow = total === 0 ? 0 : Math.min(Math.max(0, nextRowIndex), total - 1);
		const clampedColumn = Math.min(Math.max(0, nextColumnIndex), Math.max(0, columnCount - 1));
		activeRowIndex = clampedRow;
		activeColumnIndex = clampedColumn;
		if (total === 0) return;
		if (mode === 'virtual') {
			const targetScrollTop = scrollTopForIndex(
				clampedRow,
				scrollTop,
				effectiveViewportHeight,
				rowHeight,
				total
			);
			scrollTop = targetScrollTop;
			if (scrollerEl !== null) scrollerEl.scrollTop = targetScrollTop;
		} else {
			const nextPage = clampPage(Math.floor(clampedRow / pageSize) + 1, total, pageSize);
			if (nextPage !== page) page = nextPage;
		}
		await tick();
		focusCell(clampedRow, clampedColumn);
	}

	function handleCellKeydown(event: KeyboardEvent, rowIndex: number, columnIndex: number): void {
		const pageJump =
			mode === 'paged' ? pageSize : Math.max(1, Math.floor(effectiveViewportHeight / rowHeight));
		switch (event.key) {
			case 'ArrowDown':
				event.preventDefault();
				void moveActiveCell(rowIndex + 1, columnIndex);
				break;
			case 'ArrowUp':
				event.preventDefault();
				void moveActiveCell(rowIndex - 1, columnIndex);
				break;
			case 'ArrowRight':
				event.preventDefault();
				void moveActiveCell(rowIndex, columnIndex + 1);
				break;
			case 'ArrowLeft':
				event.preventDefault();
				void moveActiveCell(rowIndex, columnIndex - 1);
				break;
			case 'Home':
				event.preventDefault();
				if (event.ctrlKey || event.metaKey) {
					void moveActiveCell(0, columnIndex);
				} else {
					void moveActiveCell(rowIndex, 0);
				}
				break;
			case 'End':
				event.preventDefault();
				if (event.ctrlKey || event.metaKey) {
					void moveActiveCell(total - 1, columnIndex);
				} else {
					void moveActiveCell(rowIndex, columnCount - 1);
				}
				break;
			case 'PageDown':
				event.preventDefault();
				void moveActiveCell(rowIndex + pageJump, columnIndex);
				break;
			case 'PageUp':
				event.preventDefault();
				void moveActiveCell(rowIndex - pageJump, columnIndex);
				break;
			case ' ':
			case 'Enter':
				if (columnIndex === 0 && total > 0) {
					event.preventDefault();
					toggleRowSelected(getRowId(sortedRows[rowIndex]));
				}
				break;
			default:
				break;
		}
	}

	function handleScroll(): void {
		if (scrollerEl !== null) scrollTop = scrollerEl.scrollTop;
	}

	// Measure the scroller for the virtual window. Guarded so environments
	// without ResizeObserver (jsdom) simply keep the fallback height.
	onMount(() => {
		const measure = (): void => {
			if (scrollerEl !== null) viewportHeight = scrollerEl.clientHeight;
		};
		measure();
		if (typeof ResizeObserver !== 'undefined' && scrollerEl !== null) {
			const observer = new ResizeObserver(measure);
			observer.observe(scrollerEl);
			return () => observer.disconnect();
		}
	});

	function handlePageSizeChange(value: string | undefined): void {
		const next = Number(value);
		if (Number.isFinite(next) && next > 0) pageSize = next;
	}
</script>

<div class="space-y-2" data-vael-part="data-grid">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<p aria-live="polite" class="text-sm text-muted-foreground">
			{sortAnnouncement}
			{#if selectedIds.size > 0}
				· {formatRowCount(selectedIds.size)} selected
			{/if}
		</p>
		<Popover.Root bind:open={columnsOpen}>
			<Popover.Trigger>
				{#snippet child({ props })}
					<Button
						{...props}
						type="button"
						variant="outline"
						size="sm"
						class="min-h-11 px-3 sm:min-h-9"
					>
						<Columns3 aria-hidden="true" />
						Columns
					</Button>
				{/snippet}
			</Popover.Trigger>
			<Popover.Content align="end" class="w-72 space-y-3">
				<p class="text-sm font-medium">Show and size columns</p>
				{#each columns as column (column.id)}
					{@const isOnlyVisible = visibleColumns.length === 1 && visibleColumns[0].id === column.id}
					<div class="space-y-1.5">
						<div class="flex min-h-11 items-center gap-2 sm:min-h-9">
							<Checkbox
								id="data-grid-column-{column.id}"
								checked={!hiddenColumnIds.has(column.id)}
								disabled={isOnlyVisible}
								onCheckedChange={(checked) => setColumnVisible(column, checked)}
								aria-label="Show {column.header} column"
							/>
							<Label for="data-grid-column-{column.id}" class="flex-1">
								{column.header}
							</Label>
							<span class="text-xs text-muted-foreground tabular-nums">
								{columnWidth(column)}px
							</span>
						</div>
						<Slider
							type="single"
							value={columnWidth(column)}
							min={column.minWidth ?? 72}
							max={column.maxWidth ?? 400}
							step={2}
							disabled={hiddenColumnIds.has(column.id)}
							aria-label="{column.header} column width"
							onValueChange={(value) => setColumnWidth(column, value)}
						/>
					</div>
				{/each}
			</Popover.Content>
		</Popover.Root>
	</div>

	<div
		bind:this={scrollerEl}
		data-grid-scroller
		data-rendered-rows={displayed.length}
		data-total-rows={total}
		class="relative max-h-[26.25rem] min-h-40 overflow-auto border border-border"
		style="border-radius: 0px"
		onscroll={handleScroll}
		onfocusin={handleGridFocusIn}
		onfocusout={handleGridFocusOut}
	>
		<Table.Root
			role="grid"
			aria-label={label}
			aria-rowcount={total + 1}
			aria-colcount={columnCount}
			aria-busy={loading || undefined}
			class="min-w-[38rem] table-fixed"
		>
			<colgroup>
				<col style="width: 2.5rem" />
				{#each visibleColumns as column (column.id)}
					<col style="width: {columnWidth(column)}px" />
				{/each}
			</colgroup>
			<Table.Header>
				<Table.Row role="row" aria-rowindex={1}>
					<Table.Head
						role="columnheader"
						aria-colindex={1}
						scope="col"
						class="sticky top-0 z-10 w-10 bg-background"
					>
						<Checkbox
							checked={allDisplayedSelected}
							indeterminate={someDisplayedSelected}
							onCheckedChange={(checked) => toggleDisplayedSelected(checked)}
							aria-label={mode === 'paged'
								? 'Select all rows on this page'
								: 'Select all rows in view'}
						/>
					</Table.Head>
					{#each visibleColumns as column, columnOffset (column.id)}
						<Table.Head
							role="columnheader"
							aria-colindex={columnOffset + 2}
							scope="col"
							aria-sort={sortStateFor(column)}
							class="sticky top-0 z-10 bg-background"
							style="width: {columnWidth(column)}px"
						>
							{#if column.sortable === false}
								<span class="block truncate">{column.header}</span>
							{:else}
								{@const state = sortStateFor(column)}
								<Button
									type="button"
									variant="ghost"
									size="sm"
									class="-ml-2 h-auto min-h-11 max-w-full justify-start px-2 whitespace-nowrap sm:min-h-9"
									aria-label={`Sort by ${column.header}${state === 'ascending' ? ', currently ascending' : state === 'descending' ? ', currently descending' : ''}`}
									onclick={() => toggleSort(column)}
								>
									<span class="truncate">{column.header}</span>
									{#if state === 'ascending'}
										<ArrowUp aria-hidden="true" class="shrink-0" />
									{:else if state === 'descending'}
										<ArrowDown aria-hidden="true" class="shrink-0" />
									{:else}
										<ArrowUpDown aria-hidden="true" class="shrink-0 opacity-60" />
									{/if}
								</Button>
							{/if}
						</Table.Head>
					{/each}
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#if loading}
					<Table.Row role="row" aria-rowindex={2}>
						<Table.Cell colspan={columnCount} class="text-muted-foreground">
							Loading records…
						</Table.Cell>
					</Table.Row>
				{:else if total === 0}
					<Table.Row role="row" aria-rowindex={2}>
						<Table.Cell colspan={columnCount} class="text-muted-foreground">
							{emptyMessage}
						</Table.Cell>
					</Table.Row>
				{:else}
					{#if mode === 'virtual' && window.topSpacer > 0}
						<Table.Row aria-hidden="true" class="border-b-0 hover:bg-transparent">
							<Table.Cell
								colspan={columnCount}
								class="p-0 align-top"
								style="height: {window.topSpacer}px"
							>
								<span class="sr-only">Skipped rows above</span>
							</Table.Cell>
						</Table.Row>
					{/if}
					{#each displayed as entry (getRowId(entry.row))}
						{@const rowId = getRowId(entry.row)}
						{@const isSelected = selectedIds.has(rowId)}
						<Table.Row
							role="row"
							aria-rowindex={entry.index + 2}
							aria-selected={isSelected}
							data-state={isSelected ? 'selected' : undefined}
							data-grid-row={rowId}
							style="height: {rowHeight}px"
							class="hover:bg-muted/50"
						>
							<Table.Cell
								role="gridcell"
								aria-colindex={1}
								aria-selected={isSelected}
								tabindex={entry.index === tabStopIndex && activeColumnIndex === 0 ? 0 : -1}
								data-grid-cell="{rowId}:0"
								class="w-10 outline-none focus-visible:bg-muted focus-visible:shadow-[inset_0_0_0_2px_var(--vael-focus-ring)] {density ===
								'comfortable'
									? 'py-3.5'
									: ''}"
								onkeydown={(event) => handleCellKeydown(event, entry.index, 0)}
								onfocus={() => {
									activeRowIndex = entry.index;
									activeColumnIndex = 0;
								}}
							>
								<Checkbox
									checked={isSelected}
									tabindex={-1}
									onCheckedChange={() => toggleRowSelected(rowId)}
									aria-label="Select {rowLabel !== undefined ? rowLabel(entry.row) : rowId}"
								/>
							</Table.Cell>
							{#each visibleColumns as column, columnOffset (column.id)}
								{@const cellColumnIndex = columnOffset + 1}
								<Table.Cell
									role="gridcell"
									aria-colindex={cellColumnIndex + 1}
									aria-selected={isSelected}
									tabindex={entry.index === tabStopIndex && activeColumnIndex === cellColumnIndex
										? 0
										: -1}
									data-grid-cell="{rowId}:{cellColumnIndex}"
									class="overflow-hidden outline-none focus-visible:bg-muted focus-visible:shadow-[inset_0_0_0_2px_var(--vael-focus-ring)] {column.align ===
									'right'
										? 'text-right'
										: column.align === 'center'
											? 'text-center'
											: ''} {density === 'comfortable' ? 'py-3.5' : ''}"
									style="width: {columnWidth(column)}px"
									onkeydown={(event) => handleCellKeydown(event, entry.index, cellColumnIndex)}
									onfocus={() => {
										activeRowIndex = entry.index;
										activeColumnIndex = cellColumnIndex;
									}}
								>
									<span class="block truncate">{cellText(entry.row, column)}</span>
								</Table.Cell>
							{/each}
						</Table.Row>
					{/each}
					{#if mode === 'virtual' && window.bottomSpacer > 0}
						<Table.Row aria-hidden="true" class="border-b-0 hover:bg-transparent">
							<Table.Cell
								colspan={columnCount}
								class="p-0 align-top"
								style="height: {window.bottomSpacer}px"
							>
								<span class="sr-only">Skipped rows below</span>
							</Table.Cell>
						</Table.Row>
					{/if}
				{/if}
			</Table.Body>
		</Table.Root>
	</div>

	{#if mode === 'paged' && total > 0}
		<div class="flex flex-wrap items-center justify-between gap-3">
			<div class="flex items-center gap-2">
				<Label for="data-grid-page-size">Rows per page</Label>
				<Select.Root type="single" value={`${pageSize}`} onValueChange={handlePageSizeChange}>
					<Select.Trigger
						id="data-grid-page-size"
						class="h-11 min-h-11 w-20 sm:min-h-9"
						aria-label="Rows per page, currently {pageSize}"
					>
						<span>{pageSize}</span>
					</Select.Trigger>
					<Select.Content>
						{#each PAGE_SIZE_OPTIONS as option (option.value)}
							<Select.Item value={option.value} label={option.label} class="min-h-11">
								{option.label}
							</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</div>
			<Pagination.Root
				count={total}
				perPage={pageSize}
				bind:page
				aria-label="Work records pages"
				class="mx-0 w-auto justify-start"
			>
				{#snippet children({ pages })}
					<Pagination.Content>
						<Pagination.Item>
							<Pagination.Previous />
						</Pagination.Item>
						{#each pages as pageItem (pageItem.key)}
							{#if pageItem.type === 'page'}
								<Pagination.Item>
									<Pagination.Link page={pageItem} isActive={pageItem.value === paged.page}>
										{pageItem.value}
									</Pagination.Link>
								</Pagination.Item>
							{:else}
								<Pagination.Item>
									<Pagination.Ellipsis />
								</Pagination.Item>
							{/if}
						{/each}
						<Pagination.Item>
							<Pagination.Next />
						</Pagination.Item>
					</Pagination.Content>
				{/snippet}
			</Pagination.Root>
			<p class="text-sm text-muted-foreground tabular-nums" aria-live="polite">
				Rows {formatRowCount(paged.rangeStart)}–{formatRowCount(paged.rangeEnd)} of
				{formatRowCount(total)}
			</p>
		</div>
	{/if}
</div>
