import { type ReactNode, useRef } from "react";

import { useOverlayScrollbars } from "../../hooks/useOverlayScrollbars";

/** Keep one scroll position per section while its navigation remains in reach.
 * @returns The keyboard-scrollable space left below the section selector.
 */
export function SectionContent({
    label,
    embedded = false,
    children,
}: {
    readonly label: string;
    /** Limit a list within a longer page without constraining its sibling cards. */
    readonly embedded?: boolean;
    readonly children: ReactNode;
}) {
    const viewport = useRef<HTMLElement>(null);
    useOverlayScrollbars(viewport);
    return (
        <div className="section-frame relative grid min-h-0 min-w-0 flex-1 grid-rows-[minmax(0,1fr)]">
            <section
                ref={viewport}
                data-ui="section-body"
                aria-label={label}
                tabIndex={0}
                className={`${embedded ? "max-h-[min(40rem,75dvh)]" : "max-h-full overscroll-contain"} min-h-0 min-w-0 self-start overflow-y-auto rounded-xl border border-primary-700 bg-primary-900 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400`}
            >
                {children}
            </section>
        </div>
    );
}
