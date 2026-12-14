import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

import { DropdownMenu, type DropdownMenuAction } from "../DropdownMenu/DropdownMenu";

/** Open editor actions at the mouse or keyboard caret without replacing native touch selection.
 * @returns A focus-managed menu scoped to the active editor.
 */
export function MarkdownContextMenu({
    actions,
}: {
    actions: readonly DropdownMenuAction[];
}) {
    const [editor] = useLexicalComposerContext();
    const [anchor, setAnchor] = useState<{
        x: number;
        y: number;
        host: HTMLElement;
        restoreFocus: () => void;
    } | null>(null);
    useEffect(() => {
        function open(event: MouseEvent) {
            const pointer = event instanceof PointerEvent ? event.pointerType : "";
            if (
                !editor.isEditable() ||
                event.shiftKey ||
                pointer === "touch" ||
                pointer === "pen" ||
                (!pointer &&
                    globalThis.matchMedia("(hover: none) and (pointer: coarse)")
                        .matches) ||
                (event.target instanceof Element &&
                    event.target.closest("button,input,select,[contenteditable=false]"))
            )
                return;
            const root = editor.getRootElement();
            if (!root) return;
            const range = root.ownerDocument.getSelection();
            const rect = range?.rangeCount
                ? range.getRangeAt(0).getBoundingClientRect()
                : root.getBoundingClientRect();
            const keyboard = event.clientX === 0 && event.clientY === 0;
            event.preventDefault();
            setAnchor({
                restoreFocus: () => editor.focus(),
                x: keyboard ? rect.left : event.clientX,
                y: keyboard ? rect.bottom : event.clientY,
                host:
                    root.closest<HTMLElement>('[data-ui="dialog-panel"]') ??
                    root.ownerDocument.body,
            });
        }
        return editor.registerRootListener((root, prev) => {
            prev?.removeEventListener("contextmenu", open);
            root?.addEventListener("contextmenu", open);
        });
    }, [editor]);
    if (!anchor) return null;
    return createPortal(
        <DropdownMenu label="Editor actions" point={anchor} actions={actions} />,
        anchor.host
    );
}
