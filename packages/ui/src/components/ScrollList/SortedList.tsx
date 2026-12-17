import {
    compareTableValues,
    type TableSort,
    type TableSortValue,
} from "@homelab/contracts/tableSort";
import { type ComponentProps, useContext, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { ListSortTarget } from "../../lib/listSortTarget";
import { scrollViewport } from "../../lib/scrollViewport";
import { SortControl } from "../Inventory/SortControl";
import { ScrollList } from "./ScrollList";

/** Sort a complete list locally or request a new server order for a paged list.
 * @param props - Row renderer and sort choices. Paged results must supply their own sort handler.
 * @returns A measured list with the field and direction controls in its panel header.
 */
export function SortedList<T>({
    fields,
    sort,
    onSortChange,
    rows,
    ...list
}: ComponentProps<typeof ScrollList<T>> & {
    readonly fields: readonly {
        readonly value: string;
        readonly label: string;
        readonly by?: (row: T) => TableSortValue;
    }[];
    readonly sort?: TableSort | null;
    readonly onSortChange?: (next: TableSort | null) => void;
}) {
    const target = useContext(ListSortTarget);
    const anchor = useRef<HTMLDivElement>(null);
    const [local, setLocal] = useState<TableSort | null>(null);
    const current = onSortChange ? (sort ?? null) : local;
    const choices = onSortChange
        ? fields
        : fields.filter((field) => field.by && !list.continuation);
    const by = choices.find((field) => field.value === current?.id)?.by;
    const ordered =
        by && current && !onSortChange
            ? rows.toSorted((a, b) => compareTableValues(by(a), by(b), current.direction))
            : rows;
    function apply(next: TableSort | null) {
        (onSortChange ?? setLocal)(next);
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
                choices.length > 0 &&
                createPortal(
                    <SortControl
                        label={list.label}
                        options={choices}
                        sort={current}
                        onChange={apply}
                        onReset={() => apply(null)}
                    />,
                    target
                )}
            <ScrollList {...list} rows={ordered} />
        </div>
    );
}
