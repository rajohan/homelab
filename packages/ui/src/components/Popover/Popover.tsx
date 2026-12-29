import { type ReactNode, type Ref, useImperativeHandle, useRef } from "react";

import { cn } from "../../lib/classNames";
import { buttonStyles } from "../Button/buttonStyles";
import { usePopup } from "./usePopup";

export interface PopoverControl {
    /** Open the panel after an explicit user action, without toggling an already open panel. */
    open: () => void;
}

/**
 * Anchor a keyboard-accessible floating panel within the available viewport.
 * @returns A shared icon trigger and lazily mounted, focus-managed panel.
 */
export function Popover({
    label,
    trigger,
    children,
    controlRef,
    anchor = "bottom end",
    panelClassName,
    triggerClassName,
    layout = "default",
    triggerStyle = "icon",
    disabled = false,
    focus = false,
}: {
    readonly anchor?: "top start" | "bottom start" | "bottom end";
    /** Inset panels center on phones while keeping the anchored side on larger screens. */
    readonly layout?: "default" | "feed" | "inset";
    readonly triggerStyle?: "icon" | "label";
    readonly panelClassName?: string;
    readonly triggerClassName?: string;
    readonly disabled?: boolean;
    /** Move focus into a form when the panel opens. */
    readonly focus?: boolean;
    readonly label: string;
    readonly trigger: ReactNode;
    readonly children: ReactNode | ((controls: { close: () => void }) => ReactNode);
    readonly controlRef?: Ref<PopoverControl> | undefined;
}) {
    const triggerRef = useRef<HTMLButtonElement>(null);
    const popup = usePopup(triggerRef, anchor, focus ? "form" : undefined);
    useImperativeHandle(controlRef, () => ({
        open: () => {
            if (triggerRef.current?.getAttribute("aria-expanded") === "false")
                triggerRef.current.click();
        },
    }));
    return (
        <div className="inline-flex min-w-0">
            <button
                {...popup.button}
                disabled={disabled}
                type="button"
                aria-label={label}
                title={label}
                className={buttonStyles({
                    variant: "ghost",
                    size: "field",
                    className: cn(
                        triggerStyle === "icon" ? "relative size-11 p-0" : "px-3",
                        triggerClassName
                    ),
                })}
            >
                {trigger}
            </button>
            <div
                {...popup.panel}
                className={cn(
                    "z-40 flex w-136 max-w-(--popup-width) flex-col overflow-hidden! rounded-xl border border-primary-700 bg-surface-panel p-4 text-primary-50 shadow-2xl shadow-black/50 sm:p-5",
                    layout === "feed" && "w-124 p-0 sm:p-0",
                    layout === "inset" &&
                        "w-[calc(var(--popup-width)-2.5rem)] max-w-80 max-sm:left-(--popup-center)! max-sm:-translate-x-1/2",
                    panelClassName
                )}
            >
                {popup.open &&
                    (typeof children === "function"
                        ? children({ close: popup.close })
                        : children)}
            </div>
        </div>
    );
}
