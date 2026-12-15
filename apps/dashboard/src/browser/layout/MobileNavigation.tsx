import { DialogLayer } from "@homelab/ui";

import { Sidebar } from "./Sidebar";

/** Display the dashboard navigation in a dismissible, focus-managed mobile drawer.
 * @returns A temporary sidebar while the mobile menu is active.
 */
export function MobileNavigation({
    open,
    onClose,
}: {
    readonly open: boolean;
    readonly onClose: () => void;
}) {
    if (!open) return null;
    return (
        <DialogLayer label="Homelab navigation" onClose={onClose}>
            <aside
                data-ui="dialog-panel"
                data-drawer=""
                className="flex h-dvh w-72 max-w-[90vw] flex-col border-r border-primary-700 bg-primary-950 shadow-2xl"
            >
                <Sidebar onClose={onClose} onNavigate={onClose} />
            </aside>
        </DialogLayer>
    );
}
