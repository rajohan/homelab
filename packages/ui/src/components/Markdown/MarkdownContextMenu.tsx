import { Menu, MenuButton, MenuItem, MenuItems } from "@headlessui/react";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import type { LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";

type Command = {
    id: string;
    label: string;
    icon: LucideIcon;
    disabled?: boolean;
    onSelect: () => void;
};

/** Open editor actions at the mouse or keyboard caret without replacing native touch selection.
 * @returns A focus-managed menu scoped to the active editor.
 */
export function MarkdownContextMenu({ actions }: { actions: Command[] }) {
    const [editor] = useLexicalComposerContext();
    const button = useRef<HTMLButtonElement>(null);
    const [anchor, setAnchor] = useState<{
        x: number;
        y: number;
        host: HTMLElement;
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
            flushSync(() =>
                setAnchor({
                    x: keyboard ? rect.left : event.clientX,
                    y: keyboard ? rect.bottom : event.clientY,
                    host:
                        root.closest<HTMLElement>('[data-ui="dialog-panel"]') ??
                        root.ownerDocument.body,
                })
            );
            if (button.current?.getAttribute("aria-expanded") !== "true")
                button.current?.click();
        }
        return editor.registerRootListener((root, prev) => {
            prev?.removeEventListener("contextmenu", open);
            root?.addEventListener("contextmenu", open);
        });
    }, [editor]);
    if (!anchor) return null;
    return createPortal(
        <Menu>
            <MenuButton
                type="button"
                aria-label="Editor actions"
                tabIndex={-1}
                ref={button}
                className="pointer-events-none fixed size-px opacity-0"
                style={{ left: anchor.x, top: anchor.y }}
                onFocus={() => {
                    if (button.current?.getAttribute("aria-expanded") === "false")
                        editor.focus();
                }}
            />
            <MenuItems
                modal={false}
                anchor={{ to: "bottom start", gap: 2, padding: 8 }}
                aria-label="Editor actions"
                className="z-85 max-h-[min(25rem,70dvh)] w-48 overflow-y-auto overscroll-contain rounded-lg border border-primary-600 bg-surface-card p-1 text-sm text-primary-100 shadow-xl outline-none"
                onKeyDown={(e) => {
                    if (e.key === "Escape") requestAnimationFrame(() => editor.focus());
                }}
            >
                {actions.map(({ id, label, icon: Icon, disabled, onSelect }) => (
                    <MenuItem
                        key={id}
                        as="button"
                        type="button"
                        disabled={disabled ?? false}
                        onClick={onSelect}
                        className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left data-disabled:opacity-45 data-focus:bg-primary-700"
                    >
                        <Icon size={15} aria-hidden />
                        {label}
                    </MenuItem>
                ))}
            </MenuItems>
        </Menu>,
        anchor.host
    );
}
