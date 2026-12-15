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
        <div className="grid min-w-0 gap-2">
            {attention}
            {children && (
                <div className="chat-composer min-w-0 overflow-hidden rounded-[1.25rem] border border-white/15 bg-surface-card p-2 transition-[border-color,box-shadow] focus-within:border-accent-400/70 focus-within:ring-2 focus-within:ring-accent-400/10 motion-reduce:transition-none sm:p-3">
                    {children}
                </div>
            )}
        </div>
    );
}
