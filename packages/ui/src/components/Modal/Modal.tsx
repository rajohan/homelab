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
    const scrollArea = {
        "aria-label": `${title} content`,
        "data-ui": "overlay-body",
        tabIndex: 0,
    };
    return (
        <DialogLayer
            label={title}
            description={description ? hint : undefined}
            onClose={dismissible ? onClose : undefined}
        >
            <div
                ref={trackVisualViewport}
                className="absolute top-[calc(var(--visual-top,0px)+env(safe-area-inset-top))] right-[env(safe-area-inset-right)] left-[env(safe-area-inset-left)] h-[calc(var(--visual-height,100dvh)-env(safe-area-inset-top)-env(safe-area-inset-bottom))] p-3 sm:p-5 lg:p-8"
            >
                <div
                    className={cn(
                        "flex h-full min-h-0 items-center justify-center",
                        footer && "[container:modal/size]"
                    )}
                >
                    <div
                        data-ui="dialog-panel"
                        className={cn(
                            "flex max-h-full w-full min-w-0 flex-col overflow-hidden rounded-2xl border border-primary-700 bg-surface-panel text-primary-50 shadow-xl shadow-black/40 transition-opacity duration-150 motion-reduce:transition-none starting:opacity-0",
                            panels[size]
                        )}
                    >
                        <section
                            className={footer ? "dialog-content" : "contents"}
                            {...(footer && scrollArea)}
                        >
                            <div className="flex max-h-[calc(var(--visual-height,100dvh)*0.44)] shrink-0 items-start gap-x-1.5 overflow-y-auto border-b border-primary-700 bg-surface-heading px-4 py-3 sm:gap-x-3 sm:px-6 sm:py-4">
                                {Icon && (
                                    <span className="mt-1 grid size-6 shrink-0 place-items-center text-accent-300">
                                        <Icon size={21} aria-hidden="true" />
                                    </span>
                                )}
                                <div className="min-w-0 flex-1">
                                    <div className="flex items-start gap-1.5 sm:gap-3">
                                        <h2 className="min-w-0 flex-1 py-1 text-lg leading-6 font-semibold tracking-tight wrap-anywhere">
                                            <BreakableName>{title}</BreakableName>
                                        </h2>
                                        {dismissible && (
                                            <IconButton
                                                ref={fallbackFocus}
                                                icon={X}
                                                label="Close dialog"
                                                onClick={onClose}
                                                className="-my-1.5 -mr-1"
                                            />
                                        )}
                                    </div>
                                    {description && (
                                        <p
                                            id={hint}
                                            className="mt-1 text-sm leading-6 wrap-anywhere text-primary-400"
                                        >
                                            {description}
                                        </p>
                                    )}
                                </div>
                            </div>
                            <section
                                ref={contentRef}
                                {...(!footer && scrollArea)}
                                className="min-h-0 min-w-0 overflow-y-auto overscroll-contain bg-surface-panel p-4 has-[>form:only-child:empty]:hidden sm:px-6 sm:py-5"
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
