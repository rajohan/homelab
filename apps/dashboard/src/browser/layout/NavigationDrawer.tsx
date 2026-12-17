import { DialogLayer } from "@homelab/ui";
import type { ReactNode } from "react";

/** Keep temporary navigation on the left without resizing the active workspace.
 * @returns A dismissible sidebar that restores focus to its opener.
 */
export function NavigationDrawer({
    label,
    children,
    onClose,
}: {
    readonly label: string;
    readonly children: ReactNode;
    readonly onClose: () => void;
}) {
    return (
        <DialogLayer label={label} onClose={onClose}>
            <aside
                data-ui="dialog-panel"
                data-drawer=""
                className="flex h-dvh w-72 max-w-[90vw] flex-col border-r border-primary-700 bg-primary-950 shadow-2xl"
            >
                {children}
            </aside>
        </DialogLayer>
    );
}
