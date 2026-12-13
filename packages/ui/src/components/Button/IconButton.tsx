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
            variant={variant}
            {...props}
            aria-label={label}
            title={label}
            className={cn(
                "size-11 shrink-0 p-0",
                variant === "danger" &&
                    "bg-transparent text-red-300 hover:bg-red-500/15 hover:text-red-200 active:bg-red-500/25",
                className
            )}
        >
            <Icon size={20} aria-hidden="true" />
        </Button>
    );
}
