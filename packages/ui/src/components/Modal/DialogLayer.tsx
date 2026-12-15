import { type ReactNode, useEffectEvent, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";

/** Place a dialog above the application with native focus containment and focus return.
 * @param props - Accessible title, optional description and guarded dismissal handler.
 * @returns A top-layer surface isolated from any form containing its trigger.
 */
export function DialogLayer({
    label,
    description,
    onClose,
    children,
}: {
    readonly label: string;
    readonly description?: string | undefined;
    readonly onClose: () => void;
    readonly children: ReactNode;
}) {
    const ref = useRef<HTMLDialogElement>(null);
    const dismiss = useEffectEvent(onClose);
    useLayoutEffect(() => {
        const node = ref.current;
        if (!node) return;
        const doc = node.ownerDocument;
        const opener = doc.activeElement;
        node.showModal();
        node.querySelector<HTMLElement>("[data-autofocus]")?.focus({
            preventScroll: true,
        });
        let outside = false;
        const backdrop = (event: Event) =>
            event.target instanceof Element &&
            !event.target.closest('[data-ui="dialog-panel"]');
        function down(event: PointerEvent) {
            outside =
                event.button === 0 &&
                backdrop(event) &&
                !node?.querySelector(":popover-open");
            // Keep the edited field focused if dismissal opens a confirmation.
            if (outside) event.preventDefault();
        }
        function click(event: MouseEvent) {
            if (outside && backdrop(event)) dismiss();
            outside = false;
        }
        node.addEventListener("pointerdown", down);
        node.addEventListener("click", click);
        return () => {
            node.removeEventListener("pointerdown", down);
            node.removeEventListener("click", click);
            node.close();
            // A confirmation can unmount with its parent. While it is still modal
            // the browser cannot restore focus to the parent's inert opener.
            if (opener instanceof HTMLElement)
                queueMicrotask(() => {
                    if (opener.isConnected && doc.activeElement === doc.body)
                        opener.focus({ preventScroll: true });
                });
        };
    }, []);
    return createPortal(
        <dialog
            ref={ref}
            aria-label={label}
            aria-describedby={description}
            className="dialog-layer fixed inset-0 m-0 size-full max-h-none max-w-none bg-transparent text-primary-50 outline-none backdrop:bg-black/65"
            onCancel={(event) => {
                // React also delivers a portalled preview's cancel to its parent dialog.
                event.stopPropagation();
                event.preventDefault();
                onClose();
            }}
        >
            {children}
        </dialog>,
        document.body
    );
}
