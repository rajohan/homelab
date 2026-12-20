import { DropdownMenu, ghostButtonHover, IconButton } from "@homelab/ui";
import { Plus, Server, SquareTerminal, X } from "lucide-react";
import { type RefObject, useLayoutEffect, useRef } from "react";

export interface TerminalTab {
    readonly key: string;
    readonly target: string;
    readonly label: string;
    /** The running shell this view was opened to resume. */
    readonly resume?: string | undefined;
    /** The shell attached to this view, once the host has reported it. */
    readonly session?: string | undefined;
}

/** List the shells open on this page, one tab each, with a menu that opens a shell on another host.
 * @returns A keyboard-navigable tab strip that controls the terminal panels.
 */
export function TerminalTabs({
    tabs,
    selected,
    targets,
    openButton,
    full,
    closing,
    onSelect,
    onClose,
    onOpen,
}: {
    readonly tabs: readonly TerminalTab[];
    readonly selected: string | undefined;
    readonly openButton: RefObject<HTMLButtonElement | null>;
    readonly targets: readonly { readonly id: string; readonly label: string }[];
    /** Whether this page already holds as many shells as the host allows. */
    readonly full: boolean;
    /** Tabs whose shell is being ended. */
    readonly closing: ReadonlySet<string>;
    readonly onSelect: (key: string) => void;
    readonly onClose: (tab: TerminalTab) => void;
    readonly onOpen: (target: { readonly id: string; readonly label: string }) => void;
}) {
    const strip = useRef<HTMLDivElement>(null);
    // Scroll the strip alone so selecting a shell never moves the page.
    useLayoutEffect(() => {
        const list = strip.current;
        const item = list?.querySelector('[aria-selected="true"]')?.parentElement;
        if (!list || !item) return;
        const reveal = () => {
            const bounds = list.getBoundingClientRect();
            const tab = item.getBoundingClientRect();
            if (tab.left < bounds.left) list.scrollLeft += tab.left - bounds.left;
            else if (tab.right > bounds.right)
                list.scrollLeft += tab.right - bounds.right;
        };
        reveal();
        const observer = new ResizeObserver(reveal);
        observer.observe(list);
        observer.observe(item);
        return () => observer.disconnect();
    }, [selected, tabs.length]);
    return (
        <div className="flex shrink-0 items-center gap-1 rounded-t-lg border border-b-0 border-primary-700 bg-surface-heading px-1.5 pt-1">
            {tabs.length > 0 && (
                <div
                    ref={strip}
                    role="tablist"
                    aria-label="Open shells"
                    className="flex min-w-0 items-stretch gap-0.5 overflow-x-auto overscroll-x-contain"
                >
                    {tabs.map((tab) => {
                        const current = tab.key === selected;
                        const ending = closing.has(tab.key);
                        return (
                            <div
                                key={tab.key}
                                role="presentation"
                                className={`group/tab flex max-w-full items-center rounded-t-lg border border-b-0 ${current ? "shrink-0 border-primary-700 bg-primary-900 text-primary-50" : `min-w-24 border-transparent text-primary-400 transition-colors motion-reduce:transition-none ${ghostButtonHover}`}`}
                            >
                                <button
                                    type="button"
                                    role="tab"
                                    id={`terminal-tab-${tab.key}`}
                                    aria-controls={`terminal-panel-${tab.key}`}
                                    aria-selected={current}
                                    tabIndex={current ? 0 : -1}
                                    title={tab.label}
                                    className="flex h-10 max-w-48 min-w-0 grow cursor-pointer items-center gap-2 rounded-t-lg px-2.5 text-xs font-medium focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                                    aria-disabled={ending}
                                    onClick={() => {
                                        if (!ending) onSelect(tab.key);
                                    }}
                                    onKeyDown={(event) => {
                                        const items = [
                                            ...(strip.current?.querySelectorAll<HTMLButtonElement>(
                                                '[role="tab"]'
                                            ) ?? []),
                                        ];
                                        const i = items.indexOf(event.currentTarget);
                                        let next: number;
                                        if (event.key === "ArrowLeft")
                                            next = (i + items.length - 1) % items.length;
                                        else if (event.key === "ArrowRight")
                                            next = (i + 1) % items.length;
                                        else if (event.key === "Home") next = 0;
                                        else if (event.key === "End")
                                            next = items.length - 1;
                                        else return;
                                        event.preventDefault();
                                        items[next]?.focus();
                                    }}
                                >
                                    <SquareTerminal
                                        size={14}
                                        aria-hidden="true"
                                        className={current ? "shrink-0" : "hidden"}
                                    />
                                    <span className="truncate">{tab.label}</span>
                                </button>
                                {/* Any tab can be closed without selecting it first. Like the
                                    tabs, only the selected one is in the keyboard order. */}
                                <IconButton
                                    size="sm"
                                    icon={X}
                                    label={`Close shell: ${tab.label}`}
                                    tabIndex={current ? 0 : -1}
                                    busy={ending}
                                    className={`ms-auto me-0.5 size-8 min-h-8 shrink-0 text-primary-400 hover:bg-transparent hover:text-primary-50 active:bg-transparent [&_svg]:size-3.5 ${current || ending ? "" : "pointer-fine:invisible pointer-fine:group-focus-within/tab:visible pointer-fine:group-hover/tab:visible"}`}
                                    onClick={() => onClose(tab)}
                                />
                            </div>
                        );
                    })}
                </div>
            )}
            <DropdownMenu
                label={full ? "New shell: close a shell first" : "New shell"}
                triggerRef={openButton}
                icon={Plus}
                align="start"
                disabled={full}
                triggerClassName="size-9 min-h-9 [&_svg]:size-4"
                actions={targets.map((target) => ({
                    id: target.id,
                    label: target.label,
                    icon: Server,
                    onSelect: () => onOpen(target),
                }))}
            />
        </div>
    );
}
