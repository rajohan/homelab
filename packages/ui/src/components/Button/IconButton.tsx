import type { LucideIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cn } from "../../lib/classNames";
import { Button } from "./Button";

/**
 * Render an icon-only action with an accessible text label.
 * @returns The component's rendered content for its current state.
 */
export function IconButton({
    icon: Icon,
    label,
    variant = "ghost",
    className,
    ...props
}: Omit<ComponentProps<typeof Button>, "children" | "aria-label"> & {
    readonly icon: LucideIcon;
    readonly label: string;
}) {
    return (
        <Button
            variant={variant === "danger" ? "ghost" : variant}
            {...props}
            aria-label={label}
            title={label}
            className={cn(
                // The icon target sets both dimensions, including at the text button breakpoint.
                "size-11 min-h-0 shrink-0 p-0 sm:min-h-0",
                variant === "danger" &&
                    "text-red-300 actionable:hover:bg-red-500/15 actionable:hover:text-red-200 actionable:active:bg-red-500/25",
                className
            )}
        >
            <Icon size={20} aria-hidden="true" />
        </Button>
    );
}
