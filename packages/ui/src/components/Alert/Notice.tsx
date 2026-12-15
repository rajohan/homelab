import { CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../lib/classNames";

const styles = {
    neutral: [Info, "border-primary-700 bg-surface-empty text-primary-300"],
    positive: [CircleCheck, "border-emerald-500/25 bg-emerald-500/10 text-emerald-300"],
    warning: [TriangleAlert, "border-amber-500/25 bg-amber-500/10 text-amber-300"],
    danger: [CircleAlert, "border-red-500/25 bg-red-500/10 text-red-300"],
} as const;

/** Give feedback a consistent width and a visible cue independent of colour.
 * @param props - Severity and the message or inline next step for the operator.
 * @returns An immediate alert for errors or a polite status for other outcomes.
 */
export function Notice({
    tone,
    urgent = tone === "danger",
    children,
}: {
    readonly urgent?: boolean;
    readonly tone: keyof typeof styles;
    readonly children: ReactNode;
}) {
    const [Icon, style] = styles[tone];
    return (
        <div
            data-ui="notice"
            role={urgent ? "alert" : "status"}
            className={cn(
                "flex min-w-0 items-start gap-2 rounded-xl border p-3 text-sm leading-relaxed wrap-anywhere",
                style
            )}
        >
            <Icon size={16} className="mt-0.5 shrink-0" aria-hidden="true" />
            <div className="min-w-0 flex-1">{children}</div>
        </div>
    );
}
