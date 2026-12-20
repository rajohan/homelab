import {
    type KeyboardEvent,
    type MouseEvent,
    type RefObject,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from "react";

import { followAnchor, type Placement } from "../../lib/followAnchor";
const entries =
    "button:not(:disabled), a[href]:not([aria-disabled=true]), [role=option]:not([aria-disabled=true])";

/** Anchor an auto-dismissed top-layer panel and share keyboard navigation across menus.
 * @param trigger - Control that opens the panel and receives focus on dismissal.
 * @param anchor - Preferred alignment before viewport collision checks.
 * @param mode - Menu or single selection for roving focus, form for initial input focus.
 * @param closeOnBlur - Dismiss when focus leaves the desktop webview.
 * @param pointerAnchor - A context menu opened at the pointer by a hidden trigger.
 * @returns Trigger and panel attributes, visibility and an explicit close operation.
 */
export function usePopup(
    trigger: RefObject<HTMLButtonElement | null>,
    anchor: Placement,
    mode?: "menu" | "listbox" | "form",
    closeOnBlur = false,
    pointerAnchor = false
) {
    const id = useId();
    const panel = useRef<HTMLDivElement>(null);
    const [open, setOpen] = useState(false);
    const reverse = useRef(false);
    const pointer = useRef(false);
    const search = useRef({ text: "", time: 0 });
    const choices = mode === "menu" || mode === "listbox";
    function close() {
        panel.current?.hidePopover();
        trigger.current?.focus({ preventScroll: true });
    }
    useLayoutEffect(() => {
        const button = trigger.current;
        const node = panel.current;
        if (!open || !button || !node) return;
        search.current = { text: "", time: 0 };
        const stop = followAnchor(button, node, anchor);
        const items = node.querySelectorAll<HTMLElement>(entries);
        let initial: HTMLElement | undefined | null;
        if (choices)
            initial =
                node.querySelector<HTMLElement>(
                    '[aria-selected="true"]:not([aria-disabled=true])'
                ) ?? items[reverse.current ? items.length - 1 : 0];
        else if (mode === "form")
            initial =
                node.querySelector<HTMLElement>(
                    '[role="grid"] button[tabindex="0"]:enabled'
                ) ??
                node.querySelector<HTMLElement>(
                    "input:enabled,textarea:enabled,button:enabled"
                );
        // Focus the panel on a pointer open. Browsers can apply :focus-visible
        // to a programmatically focused first item even after a mouse click.
        const pointing = choices && pointer.current;
        if (pointing) node.focus({ preventScroll: true });
        if (initial) {
            if (!pointing) initial.focus({ preventScroll: true });
            // Keep adjacent options in view without moving the surrounding form.
            if (mode === "listbox" && initial.offsetParent === node)
                node.scrollTop =
                    initial.offsetTop + (initial.offsetHeight - node.clientHeight) / 2;
            else initial.scrollIntoView({ block: "nearest" });
        }
        reverse.current = false;
        const leave = () => node.hidePopover();
        // A top-layer menu escapes the scroll container that clips its trigger.
        // Dismiss it when the trigger leaves that container, without scrolling back.
        const visibility = new IntersectionObserver(
            (changes) => {
                if (changes.at(-1)?.isIntersecting === false) leave();
            },
            { root: button.ownerDocument }
        );
        visibility.observe(button);
        function focus(event: FocusEvent) {
            if (
                event.target instanceof Node &&
                !node?.contains(event.target) &&
                !button?.contains(event.target)
            )
                leave();
        }
        document.addEventListener("focusin", focus);
        if (closeOnBlur) window.addEventListener("blur", leave);
        return () => {
            visibility.disconnect();
            stop();
            document.removeEventListener("focusin", focus);
            window.removeEventListener("blur", leave);
        };
    }, [anchor, choices, closeOnBlur, mode, open, trigger]);
    function navigate(event: KeyboardEvent<HTMLDivElement>) {
        if (event.defaultPrevented || event.nativeEvent.isComposing) return;
        // A nested native popover can leave focus on the document on Escape.
        // Only its own trigger should receive focus. Keep the outer panel open.
        if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            close();
            return;
        }
        if (!choices || event.ctrlKey || event.metaKey || event.altKey) return;
        const items = [...event.currentTarget.querySelectorAll<HTMLElement>(entries)];
        if (items.length === 0) return;
        const active = document.activeElement;
        const focused = active instanceof HTMLElement ? items.indexOf(active) : -1;
        const current =
            active === event.currentTarget && mode === "listbox"
                ? items.findIndex((item) => item.getAttribute("aria-selected") === "true")
                : focused;
        const moves: Record<string, number> = {
            ArrowUp: current < 0 ? items.length - 1 : current - 1 + items.length,
            ArrowDown: current + 1,
            Home: 0,
            End: items.length - 1,
        };
        const next = moves[event.key];
        if (next !== undefined) {
            event.preventDefault();
            search.current = { text: "", time: 0 };
            items[next % items.length]?.focus();
        } else if (event.key === " " || event.key === "Enter") {
            event.preventDefault();
            if (current < 0) items[0]?.focus();
            else if (!event.repeat) items[current]?.click();
        } else if (event.key.length === 1) {
            const now = performance.now();
            const prefix = now - search.current.time < 500 ? search.current.text : "";
            const key = event.key.toLowerCase();
            const ordered = [...items.slice(current + 1), ...items.slice(0, current + 1)];
            const match = (text: string) =>
                ordered.find((item) =>
                    (item.getAttribute("aria-label") ?? item.textContent)
                        ?.trim()
                        .toLowerCase()
                        .startsWith(text)
                );
            // Prefer literal prefixes such as "00", then cycle repeated initials.
            const found = match(prefix + key);
            const cycle = !found && prefix === key;
            search.current = { text: cycle ? key : prefix + key, time: now };
            (cycle ? match(key) : found)?.focus();
        }
    }
    return {
        open,
        close,
        button: {
            ref: trigger,
            popoverTarget: id,
            "aria-expanded": open,
            "aria-controls": id,
            "data-open": open || undefined,
            onClickCapture: (event: MouseEvent<HTMLButtonElement>) => {
                pointer.current =
                    pointerAnchor ||
                    event.detail > 0 ||
                    (event.nativeEvent instanceof PointerEvent &&
                        !!event.nativeEvent.pointerType);
            },
            onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => {
                if (choices && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
                    event.preventDefault();
                    reverse.current = event.key === "ArrowUp";
                    if (!open) event.currentTarget.click();
                }
            },
        },
        panel: {
            ref: panel,
            popover: "auto" as const,
            id,
            "data-ui": "popup",
            // A retry can remove the focused button. Keep focus in the open
            // panel instead of dismissing it by focusing the section behind it.
            tabIndex: -1,
            onToggle: () => setOpen(panel.current?.matches(":popover-open") ?? false),
            onKeyDown: navigate,
        },
    };
}
