import { IconButton } from "@homelab/ui";
import { ChevronDown, ChevronRight, Plus } from "lucide-react";
import { type ReactNode, useId } from "react";

import { useSidebarOpen } from "./sidebarOpen";

/** A titled part of the sidebar, such as Channels or Agents, that opens and closes and
 * stays as the operator left it in this browser.
 * @returns The heading with an optional count and add button, and the section's groups
 * while it is open.
 */
export function SidebarSection({
    id,
    title,
    count,
    initiallyOpen = true,
    forceOpen = false,
    addLabel,
    onAdd,
    children,
}: {
    /** The section's key in the remembered open and closed state. */
    readonly id: string;
    readonly title: string;
    readonly count?: number | undefined;
    readonly initiallyOpen?: boolean;
    /** Show the section open whatever was remembered, as a search does. */
    readonly forceOpen?: boolean;
    readonly addLabel?: string;
    readonly onAdd?: () => void;
    readonly children: ReactNode;
}) {
    const [remembered, setOpen] = useSidebarOpen(`section:${id}`, initiallyOpen);
    const open = forceOpen || remembered;
    const content = useId();
    const Chevron = open ? ChevronDown : ChevronRight;
    return (
        <section aria-label={title} className="pb-2">
            <div className="flex min-h-9 items-center justify-between gap-2 pr-0.5">
                <h3 className="min-w-0 flex-1">
                    <button
                        type="button"
                        aria-expanded={open}
                        aria-controls={content}
                        disabled={forceOpen}
                        onClick={() => setOpen(!open)}
                        className="flex min-h-9 w-full items-center gap-1 rounded-lg px-1.5 text-xs font-medium text-primary-400 transition-colors hover:text-primary-100 disabled:cursor-default hover:disabled:text-primary-400"
                    >
                        <Chevron size={14} aria-hidden="true" className="shrink-0" />
                        <span className="truncate">{title}</span>
                        {count !== undefined && (
                            <span className="ml-auto pr-1 tabular-nums">
                                <span className="sr-only">, </span>
                                {count}
                            </span>
                        )}
                    </button>
                </h3>
                {onAdd && addLabel && (
                    <IconButton icon={Plus} label={addLabel} size="sm" onClick={onAdd} />
                )}
            </div>
            <div id={content} hidden={!open}>
                {open && children}
            </div>
        </section>
    );
}
