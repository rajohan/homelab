import { IconButton } from "@homelab/ui";
import { Plus } from "lucide-react";
import type { ReactNode } from "react";

/** A titled part of the sidebar, such as Channels or Folders.
 * @returns The heading, an optional add button and the section's groups.
 */
export function SidebarSection({
    title,
    addLabel,
    onAdd,
    children,
}: {
    readonly title: string;
    readonly addLabel?: string;
    readonly onAdd?: () => void;
    readonly children: ReactNode;
}) {
    return (
        <section aria-label={title} className="pb-2">
            <div className="flex min-h-9 items-center justify-between gap-2 pr-0.5 pl-2.5">
                <h3 className="text-xs font-medium text-primary-400">{title}</h3>
                {onAdd && addLabel && (
                    <IconButton icon={Plus} label={addLabel} size="sm" onClick={onAdd} />
                )}
            </div>
            {children}
        </section>
    );
}
