import { type ReactNode, useEffectEvent, useLayoutEffect, useRef } from "react";
import { createPortal } from "react-dom";

// Clicking inside a confirmation can leave the caret in its removed content,
// even after the browser has returned focus to the original field.
function rememberCaret(field: Element | null) {
    if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
        const { selectionStart, selectionEnd, selectionDirection } = field;
        if (selectionStart !== null && selectionEnd !== null)
            return () => {
                if (field.selectionStart !== null)
                    field.setSelectionRange(
                        selectionStart,
                        selectionEnd,
                        selectionDirection ?? "none"
                    );
            };
    }
    if (!(field instanceof HTMLElement && field.isContentEditable)) return;
    const selection = field.ownerDocument.getSelection();
    if (!selection?.rangeCount) return;
    const range = selection.getRangeAt(0).cloneRange();
    const backwards = selection.direction === "backward";
    if (!field.contains(range.commonAncestorContainer)) return;
    return () => {
        if (!field.contains(range.commonAncestorContainer)) return;
        if (backwards)
            selection.setBaseAndExtent(
                range.endContainer,
                range.endOffset,
                range.startContainer,
                range.startOffset
            );
        else {
            selection.removeAllRanges();
            selection.addRange(range);
        }
    };
}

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
    /** Keep the dialog open while a decision or a pending operation requires it. */
    readonly onClose: (() => void) | undefined;
    readonly children: ReactNode;
}) {
    const ref = useRef<HTMLDialogElement>(null);
    const dismiss = useEffectEvent(() => onClose?.());
    useLayoutEffect(() => {
        const node = ref.current;
        if (!node) return;
        const doc = node.ownerDocument;
        const opener = doc.activeElement;
        const restoreCaret = rememberCaret(opener);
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
            const moved =
                restoreCaret && node.contains(doc.getSelection()?.anchorNode ?? null);
            node.close();
            // A confirmation can unmount with its parent. While it is still modal
            // the browser cannot restore focus to the parent's inert opener.
            if (opener instanceof HTMLElement)
                queueMicrotask(() => {
                    if (opener.isConnected && doc.activeElement === doc.body)
                        opener.focus({ preventScroll: true });
                    if (moved && doc.activeElement === opener) restoreCaret();
                });
        };
    }, []);
    return createPortal(
        <dialog
            ref={ref}
            closedby={onClose ? "closerequest" : "none"}
            aria-label={label}
            aria-describedby={description}
            className="dialog-layer fixed inset-0 m-0 h-full max-h-none w-screen max-w-none bg-transparent text-primary-50 outline-none backdrop:bg-black/65"
            onKeyDown={(event) => {
                // A native close request can reach several dialogs in one keypress.
                // Leave embedded menus and editors in charge of their own Escape.
                if (
                    event.key !== "Escape" ||
                    event.defaultPrevented ||
                    event.nativeEvent.isComposing ||
                    !(event.target instanceof Element) ||
                    event.target.closest("dialog") !== event.currentTarget ||
                    event.currentTarget.querySelector(":popover-open")
                )
                    return;
                event.preventDefault();
                event.stopPropagation();
                if (!event.repeat) onClose?.();
            }}
            onCancel={(event) => {
                // React also delivers a portalled preview's cancel to its parent dialog.
                event.stopPropagation();
                event.preventDefault();
                onClose?.();
            }}
        >
            {children}
        </dialog>,
        document.body
    );
}
