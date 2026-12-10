import type { MiraWorkspaceTab } from "@homelab/contracts/mira";
import { IconButton } from "@homelab/ui";
import { Globe, Network, PanelRightClose } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";

/** Present the workspace chosen from the conversation menu.
 * @returns A resizable pane, full width on small screens. A live browser supplies its own header.
 */
export function ChatWorkspacePanel({
    id,
    selected,
    focusOnOpen = true,
    hasOwnHeader = false,
    children,
    onClose,
}: {
    readonly id: string;
    readonly selected: MiraWorkspaceTab;
    readonly focusOnOpen?: boolean;
    readonly hasOwnHeader?: boolean;
    readonly children: ReactNode;
    readonly onClose: () => void;
}) {
    const heading = useRef<HTMLHeadingElement>(null);
    const initialFocus = useRef(focusOnOpen);
    useEffect(() => {
        if (initialFocus.current) heading.current?.focus({ preventScroll: true });
    }, []);
    const browser = selected === "browser";
    const title = browser ? "Browser" : "Assignments";
    const Icon = browser ? Globe : Network;
    return (
        <aside
            id={"chat-workspace-" + id}
            aria-label={title}
            data-chat-side-pane
            className="flex min-h-0 min-w-0 flex-1 flex-col bg-surface-panel"
        >
            {!hasOwnHeader && (
                <header className="flex min-h-11 shrink-0 items-center gap-2 border-b border-primary-700 bg-surface-heading px-3">
                    <Icon size={16} className="text-accent-300" aria-hidden="true" />
                    <h2
                        ref={heading}
                        tabIndex={-1}
                        className="min-w-0 flex-1 text-sm font-semibold text-primary-100 outline-none"
                    >
                        {title}
                    </h2>
                    <IconButton
                        icon={PanelRightClose}
                        label="Close workspace and return to chat"
                        size="sm"
                        className="size-9 min-h-9"
                        onClick={onClose}
                    />
                </header>
            )}
            {children}
        </aside>
    );
}
