import { type LucideIcon } from "lucide-react";
import { type ReactNode, useId } from "react";

import { cn } from "../../lib/classNames";
import { Card } from "../Card/Card";
import { HeadingLabel } from "../SectionHeader/HeadingLabel";

/** Give a section in a continuous detail view a heading and space for its own controls.
 * @returns A labelled region with an optional record count and description.
 */
export function DetailSection({
    title,
    framed = true,
    icon,
    count,
    anchor,
    description,
    actions,
    children,
}: {
    readonly icon?: LucideIcon | undefined;
    readonly title: string;
    readonly framed?: boolean;
    readonly anchor?: string | undefined;
    readonly count?: number;
    readonly description?: string | undefined;
    readonly actions?: ReactNode;
    readonly children: ReactNode;
}) {
    const generatedId = useId();
    const id = anchor ?? generatedId;
    const heading = (
        <div className="@container/detail-heading flex flex-wrap items-center justify-end gap-x-3 gap-y-2 has-[>button[aria-haspopup=listbox]]:flex-nowrap">
            <h3
                id={id}
                tabIndex={anchor ? -1 : undefined}
                className="me-auto flex min-w-0 scroll-mt-4 items-center gap-2 text-base font-semibold tracking-tight"
            >
                <HeadingLabel icon={icon} className="gap-2">
                    {title}
                </HeadingLabel>
                {count !== undefined && (
                    <span className="text-xs font-normal text-primary-400 tabular-nums">
                        {count}
                    </span>
                )}
            </h3>
            {actions}
        </div>
    );
    const content = (
        <>
            {description && (
                <p
                    className={cn(
                        "text-xs leading-relaxed text-primary-400",
                        icon && "ps-7"
                    )}
                >
                    {description}
                </p>
            )}
            {children}
        </>
    );
    return framed ? (
        <Card aria-labelledby={id} className="space-y-3" header={heading}>
            {content}
        </Card>
    ) : (
        <section aria-labelledby={id} className="min-w-0 space-y-2">
            {heading}
            {content}
        </section>
    );
}
