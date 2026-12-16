import { type LucideIcon, X } from "lucide-react";
import { type ReactNode, type Ref, useId } from "react";

import { cn } from "../../lib/classNames";
import { trackVisualViewport } from "../../lib/trackVisualViewport";
import { IconButton } from "../Button/IconButton";
import { BreakableName } from "../Inventory/BreakableName";
import { DialogLayer } from "./DialogLayer";

const panels = {
    md: "max-w-lg",
    lg: "max-w-2xl",
    wide: "max-w-5xl",
    side: "h-full max-w-[min(40rem,88vw)] rounded-none border-y-0 border-r-0 max-sm:max-w-none max-sm:border-0",
};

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
    contentRef?: Ref<HTMLElement>;
    icon?: LucideIcon | undefined;
    footer?: ReactNode;
    dismissible?: boolean;
    size?: keyof typeof panels;
}) {
    const hint = useId();
    const side = size === "side";
    const scrollArea = {
        "aria-label": `${title} content`,
        "data-ui": "overlay-body",
        tabIndex: 0,
    };
    return (
        <DialogLayer
            label={title}
            description={description ? hint : undefined}
            onClose={() => {
                if (dismissible) onClose();
            }}
        >
            <div
                ref={trackVisualViewport}
                className={cn(
                    "fixed top-[calc(var(--visual-top,0px)+env(safe-area-inset-top))] right-[env(safe-area-inset-right)] left-[env(safe-area-inset-left)] h-[calc(var(--visual-height,100dvh)-env(safe-area-inset-top)-env(safe-area-inset-bottom))]",
                    !side && "p-3 sm:p-5 lg:p-8"
                )}
            >
                <div
                    className={cn(
                        "flex h-full min-h-0 items-center",
                        side ? "justify-end" : "justify-center",
                        footer && "[container:modal/size]"
                    )}
                >
                    <div
                        data-ui="dialog-panel"
                        data-drawer={side ? "end" : undefined}
                        className={cn(
                            "flex max-h-full w-full min-w-0 flex-col overflow-hidden rounded-2xl border border-primary-700 bg-surface-panel text-primary-50 shadow-xl shadow-black/40 transition-opacity duration-150 motion-reduce:transition-none starting:opacity-0",
                            panels[size]
                        )}
                    >
                        <section
                            className={
                                footer
                                    ? cn(
                                          "dialog-content",
                                          side &&
                                              "flex-auto [@media(min-height:25rem)]:scroll-pt-20"
                                      )
                                    : "contents"
                            }
                            {...(footer && scrollArea)}
                        >
                            <div
                                className={cn(
                                    "flex max-h-[calc(var(--visual-height,100dvh)*0.44)] shrink-0 flex-wrap items-start gap-x-1.5 gap-y-3 overflow-y-auto border-b border-primary-700 bg-surface-heading px-4 py-3 sm:gap-x-3 sm:px-6 sm:py-4",
                                    side && "top-0 z-10 [@media(min-height:25rem)]:sticky"
                                )}
                            >
                                {Icon && (
                                    <span
                                        className={cn(
                                            "grid size-6 shrink-0 place-items-center text-accent-300",
                                            description ? "mt-0.5" : "self-center"
                                        )}
                                    >
                                        <Icon size={21} aria-hidden="true" />
                                    </span>
                                )}
                                <div className="min-w-0 flex-1 self-center">
                                    <h2 className="min-w-0 text-lg leading-tight font-semibold tracking-tight wrap-anywhere">
                                        <BreakableName>{title}</BreakableName>
                                    </h2>
                                    {description && (
                                        <p
                                            id={hint}
                                            className="mt-1 text-sm leading-6 wrap-anywhere text-primary-400"
                                        >
                                            {description}
                                        </p>
                                    )}
                                </div>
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
                                {children}
                            </section>
                        </section>
                        {footer && (
                            <footer className="shrink-0 border-t border-primary-700 bg-surface-panel px-4 py-3 sm:px-6">
                                {footer}
                            </footer>
                        )}
                    </div>
                </div>
            </div>
        </DialogLayer>
    );
}
