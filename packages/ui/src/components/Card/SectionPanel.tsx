import type { ComponentProps, ReactNode } from "react";

import { cn } from "../../lib/classNames";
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
    ...heading
}: Omit<ComponentProps<typeof SectionHeader>, "title"> & {
    readonly title: string;
    readonly className?: string;
    readonly id?: string;
    readonly children: ReactNode;
}) {
    const header = (
        <SectionHeader title={title} {...heading} compactActions={compactActions} />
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
            <div className="flex min-w-0 flex-1 flex-col gap-3 pt-3">{children}</div>
        </Card>
    );
}
