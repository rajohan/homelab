import type { ComponentProps } from "react";

import { cn } from "../../lib/classNames";

/**
 * Render a compact status label with a semantic visual tone.
 * @returns The component's rendered content for its current state.
 */
export function Badge({
    className,
    tone = "neutral",
    ...props
}: ComponentProps<"span"> & {
    tone?: "neutral" | "info" | "positive" | "warning" | "danger";
}) {
    const classes = {
        neutral: "bg-white/8 text-primary-200",
        info: "bg-accent-400/12 text-accent-300",
        positive: "bg-emerald-400/10 text-emerald-300",
        warning: "bg-amber-500/10 text-amber-300",
        danger: "bg-red-500/10 text-red-300",
    } as const;
    return (
        <span
            data-ui="badge"
            data-tone={tone}
            className={cn(
                "inline-flex w-fit max-w-full items-center self-center rounded-md px-2 py-1 text-[0.6875rem] leading-[1.35] font-medium wrap-anywhere whitespace-normal tabular-nums",
                classes[tone],
                className
            )}
            {...props}
        />
    );
}
