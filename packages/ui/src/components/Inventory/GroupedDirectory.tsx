import { Layers } from "lucide-react";
import { type ReactNode, useId } from "react";

import { HeadingLabel } from "../SectionHeader/HeadingLabel";
import { BreakableName } from "./BreakableName";
import { OpenArrow } from "./OpenArrow";

/**
 * Present a compact alphabetical index of resources grouped by their parent.
 * @param props - Stable resource identities, presentation and one inspection action per item.
 * @returns A directory with an accessible description and status for each button.
 */
export function GroupedDirectory<T>({
    items,
    group,
    groupLabel,
    groupOrder,
    getKey,
    name,
    detail,
    status,
    onSelect,
}: {
    readonly items: readonly T[];
    readonly group: (item: T) => string;
    /** Show a known grouping (for example health severity) before remaining alphabetical groups. */
    readonly groupOrder?: readonly string[];
    readonly groupLabel: (key: string) => string;
    readonly getKey: (item: T) => string;
    readonly name: (item: T) => string;
    readonly detail: (item: T) => ReactNode;
    readonly status: (item: T) => ReactNode;
    readonly onSelect: (item: T) => void;
}) {
    const prefix = useId();
    const order = (key: string) => {
        const rank = groupOrder?.indexOf(key) ?? -1;
        return rank < 0 ? (groupOrder?.length ?? 0) : rank;
    };
    const groups = [...Map.groupBy(items, group)].toSorted(
        ([a], [b]) => order(a) - order(b) || a.localeCompare(b)
    );
    return (
        <div className="@container/directory divide-y divide-primary-700">
            {groups.map(([key, entries]) => {
                const title = groupLabel(key);
                const members = entries.toSorted((a, b) =>
                    name(a).localeCompare(name(b))
                );
                return (
                    <section
                        key={key}
                        aria-label={title}
                        className="grid min-w-0 content-start gap-x-5 gap-y-1 py-2.5 first:pt-0 last:pb-0 @min-[44rem]/directory:grid-cols-[12rem_minmax(0,1fr)]"
                    >
                        <h3 className="flex min-w-0 items-center gap-2 self-start px-1 py-2 text-sm font-semibold text-primary-200">
                            <HeadingLabel icon={Layers} size={17} className="gap-2">
                                {title}
                            </HeadingLabel>
                            <span className="text-xs font-medium text-primary-400 tabular-nums">
                                {members.length}
                            </span>
                        </h3>
                        <ul className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,9.25rem),1fr))] content-start gap-x-2 @min-[35rem]/directory:grid-cols-[repeat(auto-fill,minmax(min(100%,13rem),1fr))]">
                            {members.map((item) => {
                                const description =
                                    prefix + "-" + encodeURIComponent(getKey(item));
                                return (
                                    <li
                                        key={getKey(item)}
                                        className="flex min-w-0 items-start gap-1 only:col-span-full"
                                    >
                                        <button
                                            type="button"
                                            aria-label={`Inspect ${name(item)}`}
                                            aria-describedby={
                                                description +
                                                "-detail " +
                                                description +
                                                "-state"
                                            }
                                            className="group flex min-h-11 min-w-0 flex-1 items-center gap-1.5 rounded-md p-1 text-left text-sm hover:bg-primary-800 focus-visible:outline-2 focus-visible:outline-accent-300 @min-[35rem]/directory:gap-2 @min-[35rem]/directory:px-2"
                                            onClick={() => onSelect(item)}
                                        >
                                            <span
                                                id={description + "-state"}
                                                className="grid h-9 shrink-0 place-items-center self-start"
                                            >
                                                {status(item)}
                                            </span>
                                            <span className="min-w-0 flex-1">
                                                <span className="block font-semibold wrap-anywhere text-primary-50">
                                                    <BreakableName>
                                                        {name(item)}
                                                    </BreakableName>
                                                </span>
                                                <span
                                                    id={description + "-detail"}
                                                    className="block text-xs leading-tight wrap-anywhere text-primary-400"
                                                >
                                                    {detail(item)}
                                                </span>
                                            </span>
                                            <OpenArrow className="h-9 self-start text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300" />
                                        </button>
                                    </li>
                                );
                            })}
                        </ul>
                    </section>
                );
            })}
        </div>
    );
}
