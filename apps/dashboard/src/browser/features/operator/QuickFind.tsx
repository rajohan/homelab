import { IconButton, LoadingState, Modal } from "@homelab/ui";
import { Search } from "lucide-react";
import { lazy, Suspense, useEffect, useState } from "react";

const SearchWorkspace = lazy(() => import("./SearchWorkspace"));

/** Keep search reachable on small screens without loading data on ordinary page views.
 * @returns The shell action and, when requested, a keyboard-navigable command menu. */
export function QuickFind() {
    const [open, setOpen] = useState(false);
    useEffect(() => {
        const show = (event: KeyboardEvent) => {
            if (
                event.defaultPrevented ||
                event.isComposing ||
                event.repeat ||
                !(event.ctrlKey || event.metaKey) ||
                event.shiftKey ||
                event.altKey ||
                event.key.toLowerCase() !== "k"
            )
                return;
            if (
                document.querySelector("dialog[open]") ||
                (event.target instanceof HTMLElement &&
                    (event.target.isContentEditable ||
                        event.target.closest("input, textarea, [role=textbox], .xterm")))
            )
                return;
            event.preventDefault();
            setOpen(true);
        };
        globalThis.addEventListener("keydown", show);
        return () => globalThis.removeEventListener("keydown", show);
    }, []);
    const close = () => setOpen(false);
    return (
        <>
            <IconButton
                icon={Search}
                label="Search dashboard"
                title="Search dashboard (Ctrl+K)"
                aria-keyshortcuts="Control+k Meta+k"
                aria-haspopup="dialog"
                onClick={() => setOpen(true)}
            />
            {open && (
                <Suspense
                    fallback={
                        <Modal title="Search dashboard" icon={Search} onClose={close}>
                            <LoadingState label="Opening search…" />
                        </Modal>
                    }
                >
                    <SearchWorkspace close={close} />
                </Suspense>
            )}
        </>
    );
}
