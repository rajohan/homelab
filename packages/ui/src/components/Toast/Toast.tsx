import { CircleAlert, CircleCheck, Info, type LucideIcon, X } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { cn } from "../../lib/classNames";
import { Button } from "../Button/Button";
import { IconButton } from "../Button/IconButton";

const toastStyles = {
    neutral: [Info, "text-accent-300"],
    positive: [CircleCheck, "text-emerald-300"],
    danger: [CircleAlert, "text-red-300"],
} as const;

/** A short report of what an action did, with an optional action such as Undo. */
export interface ToastMessage {
    /** Distinguishes one report from the next, so each gets its full time. */
    readonly id: number;
    readonly message: string;
    readonly tone?: "neutral" | "positive" | "danger";
    readonly action?: {
        readonly icon: LucideIcon;
        readonly label: string;
        readonly onSelect: () => void;
    };
}

/** How long a report stays while the operator neither points at it nor focuses it. */
const SHOWN_MS = 8000;

/**
 * Report what an action did in a polite live region, with an optional action and a
 * dismiss control. The report leaves after a few seconds, but not while the pointer or
 * focus is on it. Text wraps while the actions keep their place at the end.
 * @returns The live region, holding the report while there is one.
 */
export function Toast({
    toast,
    onDismiss,
    className = "fixed bottom-[max(1rem,env(safe-area-inset-bottom))] left-1/2 z-40 w-max max-w-[min(26rem,100vw-1.5rem)] -translate-x-1/2",
}: {
    readonly toast: ToastMessage | undefined;
    readonly onDismiss: () => void;
    readonly className?: string;
}) {
    const [hovered, setHovered] = useState(false);
    const [focused, setFocused] = useState(false);
    const dismiss = useEffectEvent(onDismiss);
    const id = toast?.id;
    useEffect(() => {
        if (id === undefined || hovered || focused) return;
        const timer = setTimeout(() => dismiss(), SHOWN_MS);
        return () => clearTimeout(timer);
    }, [id, hovered, focused]);
    const [Icon, tone] = toastStyles[toast?.tone ?? "neutral"];
    return (
        <div
            aria-live="polite"
            aria-atomic="true"
            className={className}
            onPointerEnter={() => setHovered(true)}
            onPointerLeave={() => setHovered(false)}
            onFocus={() => setFocused(true)}
            onBlur={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget)) setFocused(false);
            }}
        >
            {toast && (
                <div
                    data-ui="toast"
                    className="flex min-w-0 items-center gap-1 rounded-xl border border-primary-600 bg-primary-800 py-1 ps-3 pe-1 text-sm text-primary-100 shadow-xl shadow-black/40"
                >
                    <Icon
                        size={17}
                        aria-hidden="true"
                        className={cn("me-1 shrink-0", tone)}
                    />
                    <span className="min-w-0 flex-1 py-1.5 pe-1 leading-snug wrap-anywhere">
                        {toast.message}
                    </span>
                    {toast.action && (
                        <Button
                            variant="ghost"
                            size="sm"
                            icon={toast.action.icon}
                            className="shrink-0 gap-1 px-2 text-accent-300"
                            onClick={() => {
                                setFocused(false);
                                toast.action?.onSelect();
                            }}
                        >
                            {toast.action.label}
                        </Button>
                    )}
                    <IconButton
                        icon={X}
                        label="Dismiss"
                        size="sm"
                        className="size-9 text-primary-300 pointer-coarse:size-11 [&>svg]:size-4"
                        onClick={() => {
                            setFocused(false);
                            onDismiss();
                        }}
                    />
                </div>
            )}
        </div>
    );
}
