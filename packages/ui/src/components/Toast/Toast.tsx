import { CircleAlert, CircleCheck, Info, type LucideIcon, X } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { cn } from "../../lib/classNames";
import { Button } from "../Button/Button";

const toastStyles = {
    neutral: [Info, "border-primary-600 text-primary-100"],
    positive: [CircleCheck, "border-emerald-500/40 text-emerald-300"],
    danger: [CircleAlert, "border-red-500/40 text-red-200"],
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
 * focus is on it. The dismiss control sits on the top end corner, half outside, so the
 * report keeps its width for the message; the place that shows it leaves 0.5rem of room
 * there.
 * @returns The live region, holding the report while there is one.
 */
export function Toast({
    toast,
    onDismiss,
    className = "fixed bottom-6 left-1/2 z-40 w-max max-w-[calc(100vw-3rem)] -translate-x-1/2",
}: {
    readonly toast: ToastMessage | undefined;
    readonly onDismiss: () => void;
    readonly className?: string;
}) {
    const [hovered, setHovered] = useState(false);
    const [focused, setFocused] = useState(false);
    const dismiss = useEffectEvent(onDismiss);
    useEffect(() => {
        if (!toast || hovered || focused) return;
        const timer = setTimeout(() => dismiss(), SHOWN_MS);
        return () => clearTimeout(timer);
    }, [toast, hovered, focused]);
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
                    className={cn(
                        "relative flex min-h-11 flex-wrap items-center gap-1 rounded-lg border bg-primary-800 px-3 py-1 text-sm shadow-xl shadow-black/35",
                        tone
                    )}
                >
                    <span className="flex min-w-0 flex-1 basis-40 items-start gap-2 py-1.5 wrap-anywhere">
                        <Icon size={16} aria-hidden="true" className="mt-0.5 shrink-0" />
                        <span>{toast.message}</span>
                    </span>
                    {toast.action && (
                        <Button
                            variant="ghost"
                            size="sm"
                            icon={toast.action.icon}
                            className="ms-auto text-accent-300"
                            onClick={() => {
                                setFocused(false);
                                toast.action?.onSelect();
                            }}
                        >
                            {toast.action.label}
                        </Button>
                    )}
                    <button
                        type="button"
                        aria-label="Dismiss"
                        title="Dismiss"
                        onClick={() => {
                            setFocused(false);
                            onDismiss();
                        }}
                        // The dot is small; its pointer target reaches past it, further on
                        // touch screens, but only 0.25rem past its outer edge, which keeps
                        // it inside the room left around the toast.
                        className={cn(
                            "absolute -inset-e-2 -top-2 grid size-5 place-items-center rounded-full border bg-primary-800 text-primary-300 transition-colors after:absolute after:-inset-1 hover:bg-primary-700 hover:text-primary-50 pointer-coarse:after:-inset-y-3 pointer-coarse:after:-inset-s-3",
                            toast.tone === "danger"
                                ? "border-red-500/40"
                                : "border-primary-600"
                        )}
                    >
                        <X size={12} aria-hidden="true" />
                    </button>
                </div>
            )}
        </div>
    );
}
