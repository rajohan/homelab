import { idSchema } from "@homelab/contracts/operations";
import type { TableCursor, TableSort } from "@homelab/contracts/tableSort";
import type { SQL, TransactionSQL } from "bun";
import * as v from "valibot";

import { OperationFailure } from "./errors";

interface SortColumn {
    key: SQL.Query<unknown>;
    type?: "integer" | "timestamp";
    nullable?: boolean;
}

interface PageSource {
    columns: SQL.Query<unknown>;
    fromWhere: SQL.Query<unknown>;
    id: SQL.Query<unknown>;
    fields: Readonly<Record<string, SortColumn>>;
}

function cursorParameter(
    client: SQL | TransactionSQL,
    type: SortColumn["type"],
    value: NonNullable<TableCursor["value"]>
) {
    if (type === "integer" && typeof value === "number" && Number.isSafeInteger(value))
        return client`${value}::bigint`;
    if (typeof value === "string") {
        if (!type) return client`${value}::text`;
        if (type === "timestamp" && Number.isFinite(Date.parse(value)))
            return client`${value}::timestamptz`;
    }
    throw new OperationFailure("BAD_REQUEST", "Invalid sort cursor value.");
}

/**
 * Seek across an authorized SQL result on its native sort key and UUID.
 * @param client - Dashboard pool or an enclosing read transaction.
 * @param source - Code-owned projection, filtered source and allowed sort keys.
 * @param sort - Public column and direction selected by the caller.
 * @param cursor - Last returned key and ID, independent of the continued existence of its row.
 * @param limit - Validated maximum number of entries to return.
 * @returns A stable page with missing values last and a cursor only when more rows exist.
 */
export async function sortedPage<T>(
    client: SQL | TransactionSQL,
    source: PageSource,
    sort: TableSort,
    cursor: TableCursor | undefined,
    limit: number
): Promise<{ items: T[]; nextSortCursor: TableCursor | null }> {
    const column = source.fields[sort.id];
    if (
        !column ||
        (cursor &&
            (cursor.sort.id !== sort.id ||
                cursor.sort.direction !== sort.direction ||
                !v.is(idSchema, cursor.id)))
    )
        throw new OperationFailure(
            "BAD_REQUEST",
            "The sorting cursor does not match this table."
        );

    const { key, nullable, type } = column;
    const direction = sort.direction === "ascending" ? client`ASC` : client`DESC`;
    const after = sort.direction === "ascending" ? client`>` : client`<`;
    let boundary = client`TRUE`;
    if (cursor) {
        const value = cursor.value;
        if (value === null) {
            if (!nullable)
                throw new OperationFailure(
                    "BAD_REQUEST",
                    "Unexpected empty sort cursor value."
                );
            boundary = client`${key} IS NULL AND ${source.id} ${after} ${cursor.id}::uuid`;
        } else {
            const parameter = cursorParameter(client, type, value);
            const seek = client`(${key}, ${source.id}) ${after} (${parameter}, ${cursor.id}::uuid)`;
            boundary = nullable ? client`(${seek} OR ${key} IS NULL)` : seek;
        }
    }
    // Non-null keys use the index's natural null ordering in both scan directions.
    const nullOrder = nullable ? client`NULLS LAST` : client``;
    const rows = await client<
        { data: T & { id: string }; value: TableCursor["value"] }[]
    >`
        SELECT to_jsonb(page) - '__cursor' AS data, to_jsonb(page.__cursor) AS value FROM (
            SELECT ${source.columns}, ${key} AS __cursor ${source.fromWhere}
            AND (${boundary}) ORDER BY ${key} ${direction} ${nullOrder}, ${source.id} ${direction} LIMIT ${limit + 1}
        ) page ORDER BY page.__cursor ${direction} ${nullOrder}, page.id ${direction}`;
    const last = rows.at(limit - 1);
    return {
        items: rows.slice(0, limit).map((row) => row.data),
        nextSortCursor:
            rows.length > limit && last
                ? { id: last.data.id, sort, value: last.value }
                : null,
    };
}
