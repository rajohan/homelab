import type { ToolContracts } from "./generated/tools";

export type TableCursor = NonNullable<
    ToolContracts["ops_jobs_list"]["unpagedOutput"]["nextSortCursor"]
>;
export type TableSort = TableCursor["sort"];
export type TableSortValue = TableCursor["value"] | undefined;
const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

function missing(value: TableSortValue): boolean {
    return (
        value === null ||
        value === undefined ||
        (typeof value === "number" && !Number.isFinite(value))
    );
}

/**
 * Compare typed cell values, placing missing values last in either direction.
 * @param left - Raw value, not formatted presentation text.
 * @param right - Raw value to compare against.
 * @param direction - Requested ordering.
 * @returns A negative, zero or positive comparator result.
 */
export function compareTableValues(
    left: TableSortValue,
    right: TableSortValue,
    direction: TableSort["direction"]
): number {
    if (missing(left) || missing(right))
        return Number(missing(left)) - Number(missing(right));
    const result =
        typeof left === "number" && typeof right === "number"
            ? left - right
            : collator.compare(String(left), String(right));
    return direction === "ascending" ? result : -result;
}

/**
 * Restrict the selected column and continuation to the list's published sorting options.
 * @param columns - Sort identifiers from the operation's MCP contract.
 * @returns A builder that preserves the page's other filters.
 */
export function tablePage<const Column extends string>(columns: readonly Column[]) {
    function order(sort: TableSort) {
        const id = columns.find((column) => column === sort.id);
        if (id === undefined) throw new Error("Unknown sort column");
        return { id, direction: sort.direction };
    }
    return <Page extends object>(
        { cursor, ...page }: Page & { cursor?: TableCursor },
        sort?: TableSort | null
    ) => ({
        ...page,
        ...(sort ? { sort: order(sort) } : {}),
        ...(cursor ? { cursor: { ...cursor, sort: order(cursor.sort) } } : {}),
    });
}
