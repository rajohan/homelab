import type { ComponentProps, ReactNode } from "react";

import { FeedRow } from "./FeedRow";

type DisclosureProps = Pick<
    ComponentProps<typeof FeedRow>,
    "icon" | "detail" | "status"
> & {
    readonly title: ReactNode;
    readonly children: ReactNode;
    /** Let a scrollable list fill the panel and provide its own row padding. */
    readonly flush?: boolean;
} & (
        | { readonly expanded: boolean; readonly onToggle: () => void }
        | { readonly expanded?: never; readonly onToggle?: never }
    );

/** Keep an expanded card clear of the row's full-width hover and focus area.
 * @param props - Row contents and optional parent-managed expansion for virtual lists.
 * @returns A native disclosure with a single inset panel beneath the summary.
 */
export function FeedDisclosure({
    title,
    children,
    flush = false,
    expanded,
    onToggle,
    ...row
}: DisclosureProps) {
    return (
        <details className="group min-w-0 bg-surface-panel open:pb-3" open={expanded}>
            <FeedRow
                {...row}
                disclosure
                render={({ className, children: summary }) => (
                    <summary
                        className={
                            className + " list-none [&::-webkit-details-marker]:hidden"
                        }
                        onClick={(event) => {
                            if (!onToggle) return;
                            event.preventDefault();
                            onToggle();
                        }}
                    >
                        {summary}
                    </summary>
                )}
            >
                <span className="font-medium">{title}</span>
            </FeedRow>
            <div
                className={`mx-3 mt-3 min-w-0 rounded-xl border border-white/8 bg-surface-card sm:mx-4 ${flush ? "overflow-hidden" : "p-3 sm:p-4"}`}
            >
                {children}
            </div>
        </details>
    );
}
