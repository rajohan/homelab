import type { ReactNode } from "react";

/** Give both the first message and replies the same writing surface.
 * @returns A consistent, focus-aware container for composer content, with what needs the
 * operator docked on its top edge.
 */
export function ComposerSurface({
    attention,
    children,
}: {
    /** The attention slot, shown above the writing area. */
    readonly attention?: ReactNode;
    readonly children?: ReactNode;
}) {
    return (
        <div className="overflow-hidden rounded-2xl border border-primary-600 bg-surface-card shadow-sm transition-colors focus-within:border-accent-400/70">
            {attention}
            {children && <div className="p-2 sm:p-3">{children}</div>}
        </div>
    );
}
