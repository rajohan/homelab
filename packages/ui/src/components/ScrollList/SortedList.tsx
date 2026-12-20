import type { TableSort } from "@homelab/contracts/tableSort";
import { type ComponentProps, useContext, useRef } from "react";
import { createPortal } from "react-dom";

import { ListSortTarget } from "../../lib/listSortTarget";
import { scrollViewport } from "../../lib/scrollViewport";
import { SortControl } from "../Inventory/SortControl";
import { ScrollList } from "./ScrollList";

/** Expose a paged list's server ordering in the enclosing panel header.
 * @param props - List rows, sort choices and the handler that requests a new order.
 * @returns A measured list with the field and direction controls in its panel header.
 */
export function SortedList<T>({
    fields,
    sort,
    onSortChange,
    ...list
}: ComponentProps<typeof ScrollList<T>> & {
    readonly fields: readonly {
        readonly value: string;
        readonly label: string;
    }[];
    readonly sort: TableSort;
    readonly onSortChange: (next: TableSort) => void;
}) {
    const target = useContext(ListSortTarget);
    const anchor = useRef<HTMLDivElement>(null);
    function apply(next: TableSort) {
        onSortChange(next);
        const node = anchor.current;
        const viewport = node?.closest(scrollViewport);
        if (
            node &&
            viewport &&
            node.getBoundingClientRect().top < viewport.getBoundingClientRect().top
        )
            node.scrollIntoView({ block: "start" });
    }
    return (
        <div ref={anchor} className="@container min-w-0">
            {target &&
                fields.length > 0 &&
                createPortal(
                    <SortControl
                        label={list.label}
                        options={fields}
                        sort={sort}
                        onChange={apply}
                    />,
                    target
                )}
            <ScrollList {...list} />
        </div>
    );
}
