import { type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { SectionPanel } from "../Card/SectionPanel";
import { EmptyState } from "../EmptyState/EmptyState";
import { DetailSection } from "../Modal/DetailSection";
import { SortControl } from "./SortControl";
import { type SortField, useInventorySort } from "./useInventorySort";

/** Present a measured inventory as responsive list entries, keeping its typed sort options available.
 * @returns A named list and controls scoped to its own rows.
 */
export function DetailList<T>({
    title,
    icon,
    rows,
    anchor,
    getKey,
    sorts,
    render,
    description,
    actions,
    empty,
    defaultField,
    showSort = true,
    panel = false,
}: {
    readonly icon?: LucideIcon;
    readonly title: string;
    readonly anchor?: string | undefined;
    readonly rows: readonly T[];
    readonly getKey: (row: T) => string;
    readonly sorts: readonly [SortField<T>, ...SortField<T>[]];
    readonly render: (row: T) => ReactNode;
    readonly description?: string | undefined;
    readonly actions?: ReactNode;
    readonly defaultField?: string;
    /** Use a page section heading outside a detail dialog. */
    readonly panel?: boolean;
    readonly showSort?: boolean;
    readonly empty: string;
}) {
    const { ordered, control } = useInventorySort(rows, sorts, defaultField);
    const sort = showSort && rows.length > 1 && (
        <SortControl label={title.toLowerCase()} {...control} />
    );
    const content = (
        <>
            {actions}
            {ordered.length > 0 ? (
                <ul
                    aria-label={title}
                    className="@container/entries divide-y divide-primary-700/70"
                >
                    {ordered.map((row) => (
                        <li
                            key={getKey(row)}
                            className="min-w-0 py-3 first:pt-0 last:pb-0 has-data-inspected:bg-linear-to-r has-data-inspected:from-accent-400/10 has-data-inspected:to-transparent"
                        >
                            {render(row)}
                        </li>
                    ))}
                </ul>
            ) : (
                <EmptyState message={empty} />
            )}
        </>
    );
    return panel ? (
        <SectionPanel
            title={title}
            {...(icon && { icon })}
            {...(description && { description })}
            order={sort}
            badge={
                <span className="text-xs text-primary-400 tabular-nums">
                    {rows.length}
                </span>
            }
        >
            {content}
        </SectionPanel>
    ) : (
        <DetailSection
            title={title}
            icon={icon}
            anchor={anchor}
            count={rows.length}
            description={description}
            actions={sort}
        >
            {content}
        </DetailSection>
    );
}
