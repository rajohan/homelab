import { type ReactNode, useContext, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { cn } from "../../lib/classNames";
import { scrollViewport } from "../../lib/scrollViewport";
import { TableSortTarget } from "../../lib/tableSortTarget";
import {
    type InfiniteScrollContinuation,
    InfiniteScrollTrigger,
} from "../InfiniteScrollTrigger/InfiniteScrollTrigger";
import { SortControl } from "../Inventory/SortControl";
import { Virtualizer } from "../Virtualizer/Virtualizer";
import { DataTableRow } from "./DataTableRow";
import { TableSortButton } from "./TableSortButton";
import {
    compareTableValues,
    nextTableSort,
    type TableSort,
    type TableSortValue,
} from "./tableSorting";

export interface DataColumn<T> {
    readonly id: string;
    readonly label: string;
    readonly render: (row: T) => ReactNode;
    readonly sortValue?: (row: T) => TableSortValue;
    readonly mobile?:
        | "title"
        | "status"
        | "wide"
        | "actions"
        | "footer-actions"
        | "hidden";
    /** Suppress the compact label only, or also the visible table heading when true. */
    readonly hideLabel?: boolean | "mobile";
    readonly width?: string;
}

export interface DataRowAction<T> {
    readonly label: (row: T) => string;
    readonly onSelect: (row: T) => void;
}

/**
 * Window measured rows and request the next page near the end of the scrollport.
 * @returns A labelled table which becomes stacked labelled rows on narrow containers.
 */
export function DataTable<T>({
    label,
    rows,
    columns,
    getKey,
    continuation,
    compact = false,
    rowAction,
    className,
    sort,
    onSortChange,
}: {
    readonly label: string;
    readonly rows: readonly T[];
    readonly columns: readonly DataColumn<T>[];
    readonly getKey: (row: T) => string;
    readonly continuation?: InfiniteScrollContinuation;
    readonly compact?: boolean;
    readonly rowAction?: DataRowAction<T>;
    readonly className?: string;
    readonly sort?: TableSort | null;
    readonly onSortChange?: (sort: TableSort | null) => void;
}) {
    const target = useContext(TableSortTarget);
    const listRef = useRef<HTMLTableSectionElement>(null);
    const [localSort, setLocalSort] = useState<TableSort | null>(null);
    const selectedSort = sort === undefined ? localSort : sort;
    const sortedColumn = columns.find((column) => column.id === selectedSort?.id);
    // Paged callers own ordering on the server, across every page. Never reorder
    // only the loaded subset and present it as a globally sorted inventory.
    const displayedRows =
        onSortChange || !selectedSort || !sortedColumn?.sortValue
            ? rows
            : rows.toSorted((left, right) =>
                  compareTableValues(
                      sortedColumn.sortValue!(left),
                      sortedColumn.sortValue!(right),
                      selectedSort.direction
                  )
              );
    const sortable = columns.filter(
        (column) => column.sortValue && (!continuation || onSortChange)
    );
    const applySort = (next: TableSort | null) => {
        if (onSortChange) onSortChange(next);
        else setLocalSort(next);
        // When the sticky heading is pinned, reveal the new first row.
        const table = listRef.current?.closest("table");
        const viewport = table?.closest(scrollViewport);
        if (
            table &&
            viewport &&
            table.getBoundingClientRect().top < viewport.getBoundingClientRect().top
        ) {
            table.scrollIntoView({ block: "start" });
        }
    };
    function renderRow(
        row: T,
        index: number,
        measureElement?: (element: Element | null) => void
    ) {
        return (
            <DataTableRow
                key={getKey(row)}
                row={row}
                index={index}
                measureElement={measureElement}
                columns={columns}
                compact={compact}
                {...(rowAction === undefined ? {} : { rowAction })}
            />
        );
    }
    return (
        <div className="@container scroll-anchor-boundary">
            {target &&
                sortable.length > 0 &&
                createPortal(
                    <SortControl
                        label={label}
                        sort={selectedSort}
                        options={sortable.map(({ id, label: name }) => ({
                            value: id,
                            label: name,
                        }))}
                        onChange={applySort}
                        onReset={() => applySort(null)}
                    />,
                    target
                )}
            <div
                className={cn(
                    "isolate min-w-0 overflow-clip rounded-lg border border-primary-700 bg-surface-card",
                    className
                )}
            >
                <table
                    aria-label={label}
                    className="w-full table-fixed border-separate border-spacing-0 text-sm tabular-nums @max-3xl:block"
                >
                    <thead className="sticky top-0 z-10 bg-surface-heading text-left text-xs text-primary-400 @max-3xl:sr-only">
                        <tr>
                            {columns.map((column) => (
                                <th
                                    key={column.id}
                                    scope="col"
                                    aria-sort={
                                        selectedSort?.id === column.id
                                            ? selectedSort.direction
                                            : undefined
                                    }
                                    className={cn(
                                        "border-b border-primary-700 p-3 font-medium",
                                        column.width
                                    )}
                                >
                                    {sortable.includes(column) ? (
                                        <>
                                            <span className="@3xl:hidden">
                                                {column.label}
                                            </span>
                                            <TableSortButton
                                                label={column.label}
                                                direction={
                                                    selectedSort?.id === column.id
                                                        ? selectedSort.direction
                                                        : undefined
                                                }
                                                onClick={() =>
                                                    applySort(
                                                        nextTableSort(
                                                            selectedSort,
                                                            column.id
                                                        )
                                                    )
                                                }
                                            />
                                        </>
                                    ) : (
                                        <span
                                            className={
                                                column.hideLabel === true
                                                    ? "sr-only"
                                                    : undefined
                                            }
                                        >
                                            {column.label}
                                        </span>
                                    )}
                                </th>
                            ))}
                        </tr>
                    </thead>
                    {!continuation && displayedRows.length <= 20 ? (
                        <tbody ref={listRef} className="@max-3xl:block">
                            {displayedRows.map((row, index) => renderRow(row, index))}
                        </tbody>
                    ) : (
                        <Virtualizer
                            count={displayedRows.length}
                            listRef={listRef}
                            getKey={(index) => {
                                const row = displayedRows[index];
                                return row === undefined ? String(index) : getKey(row);
                            }}
                        >
                            {({ items, before, after, measureElement }) => (
                                <tbody
                                    ref={listRef}
                                    className="[overflow-anchor:none] @max-3xl:block"
                                >
                                    <tr aria-hidden="true" className="@max-3xl:block">
                                        <td
                                            colSpan={columns.length}
                                            style={{ height: before }}
                                        />
                                    </tr>
                                    {items.map((item) => {
                                        const row = displayedRows[item.index];
                                        return row === undefined
                                            ? null
                                            : renderRow(row, item.index, measureElement);
                                    })}
                                    <tr aria-hidden="true" className="@max-3xl:block">
                                        <td
                                            colSpan={columns.length}
                                            style={{
                                                height: after,
                                            }}
                                        />
                                    </tr>
                                </tbody>
                            )}
                        </Virtualizer>
                    )}
                </table>
                {continuation && (
                    <InfiniteScrollTrigger itemCount={rows.length} {...continuation} />
                )}
            </div>
        </div>
    );
}
