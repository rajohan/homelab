import { type ComponentProps, type ReactNode, useState } from "react";

import { cn } from "../../lib/classNames";
import { ListSortTarget } from "../../lib/listSortTarget";
import { SectionHeader } from "../SectionHeader/SectionHeader";
import { Card } from "./Card";

/** Group a named section and its controls on one surface. Children supply their own content layout.
 * @param props - The visible heading, optional status or navigation, and the section content.
 * @returns A named region with a shared header and responsive padding, divided from its content when it has any.
 */
export function SectionPanel({
    title,
    children,
    className,
    id,
    compactActions = true,
    listSort = false,
    ...heading
}: Omit<ComponentProps<typeof SectionHeader>, "title"> & {
    readonly title: string;
    /** Place the child list's sort picker in the header. */
    readonly listSort?: boolean;
    readonly className?: string;
    readonly id?: string;
    readonly children: ReactNode;
}) {
    const [target, setTarget] = useState<HTMLDivElement | null>(null);
    const header = (
        <SectionHeader
            title={title}
            {...heading}
            order={
                listSort ? <div ref={setTarget} className="contents" /> : heading.order
            }
            compactActions={compactActions}
        />
    );
    // A section with nothing under its heading gets no divider.
    if (
        children === undefined ||
        children === null ||
        children === false ||
        children === ""
    ) {
        return (
            <Card id={id} aria-label={title} className={cn("py-3 sm:py-4", className)}>
                {header}
            </Card>
        );
    }
    return (
        <Card
            id={id}
            aria-label={title}
            className={cn("flex flex-col", className)}
            header={header}
        >
            <div className="flex min-w-0 flex-1 flex-col gap-3 pt-3">
                <ListSortTarget value={target}>{children}</ListSortTarget>
            </div>
        </Card>
    );
}
