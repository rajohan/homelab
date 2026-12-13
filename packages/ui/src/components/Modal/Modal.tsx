import {
    Description,
    Dialog,
    DialogBackdrop,
    DialogPanel,
    DialogTitle,
} from "@headlessui/react";
import { type LucideIcon, X } from "lucide-react";
import { type ReactNode, type Ref, useState } from "react";

import { cn } from "../../lib/classNames";
import { TableSortTarget } from "../../lib/tableSortTarget";
import { trackVisualViewport } from "../../lib/trackVisualViewport";
import { IconButton } from "../Button/IconButton";
import { BreakableName } from "../Inventory/BreakableName";

// A closing menu can reclaim focus from the non-tabbable dialog root.
// Prefer a form's explicit focus target, otherwise give the close button focus.
function fallbackFocus(button: HTMLButtonElement | null) {
    if (!button) return;
    const panel = button.closest('[data-ui="dialog-panel"]');
    if (panel && !panel.querySelector("[data-autofocus]")) button.dataset.autofocus = "";
}

/**
 * Present a dismissible, focus-managed dialog with a shared title and close control.
 * @returns The component's rendered content for its current state.
 */
export function Modal({
    title,
    children,
    onClose,
    description,
    titleAccessory,
    tableSort = false,
    keepTitleAccessoryInline = false,
    navigation,
    contentRef,
    icon: Icon,
    footer,
    dismissible = true,
    size = "md",
}: {
    title: string;
    children: ReactNode;
    onClose: () => void;
    description?: string;
    titleAccessory?: ReactNode;
    tableSort?: boolean;
    keepTitleAccessoryInline?: boolean;
    navigation?: ReactNode;
    contentRef?: Ref<HTMLElement>;
    icon?: LucideIcon | undefined;
    footer?: ReactNode;
    dismissible?: boolean;
    size?: "md" | "wide" | "detail" | "inspector" | "xl";
}) {
    const [target, setTarget] = useState<HTMLDivElement | null>(null);
    const scrollArea = {
        "aria-label": `${title} content`,
        "data-ui": "overlay-body",
        tabIndex: 0,
    };
    return (
        <Dialog
            open
            onClose={() => {
                if (dismissible) onClose();
            }}
            className="relative z-50 outline-none"
        >
            <DialogBackdrop className="fixed inset-0 bg-black/65 transition-opacity duration-200 motion-reduce:transition-none starting:opacity-0" />
            <div
                ref={trackVisualViewport}
                className="fixed top-[calc(var(--visual-top,0px)+env(safe-area-inset-top))] right-[env(safe-area-inset-right)] left-[env(safe-area-inset-left)] h-[calc(var(--visual-height,100dvh)-env(safe-area-inset-top)-env(safe-area-inset-bottom))] p-3 sm:p-5 lg:p-8"
            >
                <div
                    className={cn(
                        "flex h-full min-h-0 items-center justify-center",
                        footer && "[container:modal/size]"
                    )}
                >
                    <DialogPanel
                        data-ui="dialog-panel"
                        className={cn(
                            "flex max-h-full w-full min-w-0 flex-col overflow-hidden rounded-xl border border-primary-700 bg-surface-panel text-primary-50 shadow-xl shadow-black/40 transition-opacity duration-150 motion-reduce:transition-none starting:opacity-0",
                            {
                                xl: "max-w-7xl",
                                wide: "max-w-5xl",
                                detail: "max-w-5xl",
                                inspector: "h-full max-w-5xl",
                                md: "max-w-lg",
                            }[size]
                        )}
                    >
                        <section
                            className={footer ? "dialog-content" : "contents"}
                            {...(footer && scrollArea)}
                        >
                            <div className="@container/section-header flex max-h-[calc(var(--visual-height,100dvh)*0.44)] shrink-0 flex-wrap items-start gap-x-1.5 gap-y-3 overflow-y-auto border-b border-primary-700 bg-surface-heading px-4 py-3 sm:gap-x-3 sm:px-6 sm:py-4">
                                {Icon && (
                                    <span className="mt-0.5 grid size-10 shrink-0 place-items-center rounded-lg bg-surface-panel text-accent-300">
                                        <Icon size={21} aria-hidden="true" />
                                    </span>
                                )}
                                <div className="@container/title min-w-0 flex-1 self-center">
                                    <div
                                        className={
                                            keepTitleAccessoryInline
                                                ? "flex flex-wrap items-center gap-x-3 gap-y-2 @min-[22rem]/title:flex-nowrap @min-[22rem]/title:items-start"
                                                : "flex flex-wrap items-center gap-x-3 gap-y-2"
                                        }
                                    >
                                        <DialogTitle className="min-w-0 text-xl leading-tight font-semibold tracking-tight wrap-anywhere @max-[10rem]/title:text-lg">
                                            <BreakableName>{title}</BreakableName>
                                        </DialogTitle>
                                        {titleAccessory && (
                                            <div className="flex max-w-full shrink-0 flex-wrap items-center gap-1.5">
                                                {titleAccessory}
                                            </div>
                                        )}
                                    </div>
                                    {description && (
                                        <Description className="mt-1 text-sm leading-6 wrap-anywhere text-primary-400">
                                            {description}
                                        </Description>
                                    )}
                                </div>
                                {tableSort && (
                                    <div
                                        ref={setTarget}
                                        className="w-11 shrink-0 empty:hidden has-[button+button]:w-23 @min-[32rem]/section-header:w-56 @3xl/section-header:hidden"
                                    />
                                )}
                                {navigation && (
                                    <div className="order-last w-full sm:order-0 sm:w-auto sm:self-center">
                                        {navigation}
                                    </div>
                                )}
                                {dismissible && (
                                    <IconButton
                                        ref={fallbackFocus}
                                        icon={X}
                                        label="Close dialog"
                                        onClick={onClose}
                                        className="-mr-1 self-start"
                                    />
                                )}
                            </div>
                            <section
                                ref={contentRef}
                                {...(!footer && scrollArea)}
                                className="min-h-0 min-w-0 overflow-y-auto overscroll-contain bg-surface-panel p-4 has-[>form:empty]:hidden sm:px-6 sm:py-5"
                            >
                                <TableSortTarget value={target}>
                                    {children}
                                </TableSortTarget>
                            </section>
                        </section>
                        {footer && (
                            <footer className="shrink-0 border-t border-primary-700 bg-surface-panel px-4 py-3 sm:px-6">
                                {footer}
                            </footer>
                        )}
                    </DialogPanel>
                </div>
            </div>
        </Dialog>
    );
}
