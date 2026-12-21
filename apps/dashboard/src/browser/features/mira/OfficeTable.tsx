import { Virtualizer } from "@homelab/ui";
import { useRef } from "react";

/** Render saved cell values without interpreting formulas or Markdown.
 * @param props - Immutable rows in source order, including gaps between cells.
 * @returns A horizontally scrollable table using the inspector for vertical scrolling.
 */
export function OfficeTable({ rows }: { readonly rows: readonly (readonly string[])[] }) {
    const body = useRef<HTMLTableSectionElement>(null);
    // Derive column widths once from the whole section. Virtualizing a long
    // sheet must not move the columns when a wider value enters the viewport.
    const widths: number[] = [];
    for (const row of rows) {
        for (const [column, value] of row.entries()) {
            widths[column] = Math.max(
                widths[column] ?? 4,
                Math.min(17, 1.5 + value.length * 0.46)
            );
        }
    }
    const total = widths.reduce((a, b) => a + b, 0);
    function renderRow(index: number, measure?: (node: Element | null) => void) {
        const row = rows[index]!;
        return (
            <tr
                key={index}
                aria-rowindex={index + 1}
                data-index={index}
                ref={measure}
                className={index % 2 ? "bg-white/4" : undefined}
            >
                {row.map((value, column) => (
                    <td
                        key={column}
                        className="border-r border-white/8 px-2.5 py-2 align-top wrap-anywhere whitespace-pre-wrap last:border-0"
                    >
                        {value}
                    </td>
                ))}
            </tr>
        );
    }
    return (
        <section
            className="min-w-0 overflow-x-auto rounded-lg border border-primary-700 bg-surface-card focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
            aria-label="Document table"
            tabIndex={0}
        >
            <table
                className="w-full table-fixed border-collapse text-left text-sm text-primary-200 tabular-nums"
                style={{ minWidth: total + "rem" }}
                aria-rowcount={rows.length}
            >
                <colgroup>
                    {widths.map((width, column) => (
                        <col
                            key={column}
                            style={{ width: (100 * width) / total + "%" }}
                        />
                    ))}
                </colgroup>
                {rows.length > 64 ? (
                    <Virtualizer count={rows.length} listRef={body} getKey={String}>
                        {({ items, before, after, measureElement }) => (
                            <tbody ref={body} className="[overflow-anchor:none]">
                                <tr aria-hidden="true" style={{ height: before }} />
                                {items.map(({ index }) =>
                                    renderRow(index, measureElement)
                                )}
                                <tr aria-hidden="true" style={{ height: after }} />
                            </tbody>
                        )}
                    </Virtualizer>
                ) : (
                    <tbody>{rows.map((_, index) => renderRow(index))}</tbody>
                )}
            </table>
        </section>
    );
}
