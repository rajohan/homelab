import { Button as HeadlessButton } from "@headlessui/react";
import { LoaderCircle, type LucideIcon } from "lucide-react";
import type { ComponentProps, MouseEvent } from "react";

import { cn } from "../../lib/classNames";
import { type ButtonSize, buttonStyles, type ButtonVariant } from "./buttonStyles";

function blockRepeat(event: MouseEvent<HTMLButtonElement>) {
    event.preventDefault();
    event.stopPropagation();
}

/**
 * Render a shared action button that disables interaction while work is pending.
 * @returns The component's rendered content for its current state.
 */
export function Button({
    className,
    disabled = false,
    ref = null,
    type = "button",
    children,
    icon: Icon,
    busy = false,
    busyLabel = "Please wait…",
    fullWidth = false,
    variant = "primary",
    size = "md",
    ...props
}: Omit<ComponentProps<"button">, "autoFocus"> & {
    readonly icon?: LucideIcon;
    readonly busy?: boolean;
    readonly busyLabel?: string;
    readonly fullWidth?: boolean;
    readonly variant?: ButtonVariant;
    readonly size?: ButtonSize;
}) {
    // Keep keyboard focus during a retry. Submit and reset must also block native form actions.
    const pendingAction = busy && type === "button" && !disabled;
    const content = (
        <>
            {Icon && <Icon size={16} aria-hidden="true" className="shrink-0" />}
            {children}
        </>
    );
    return (
        <HeadlessButton
            {...props}
            disabled={disabled || (busy && !pendingAction)}
            aria-disabled={pendingAction || props["aria-disabled"]}
            onClickCapture={pendingAction ? blockRepeat : props.onClickCapture}
            ref={ref}
            type={type}
            aria-busy={busy || props["aria-busy"] || undefined}
            aria-label={props["aria-label"] ?? (busy ? busyLabel : undefined)}
            className={buttonStyles({
                className: cn(
                    busy && "relative",
                    pendingAction && "opacity-50",
                    className
                ),
                variant,
                size,
                fullWidth,
            })}
        >
            {busy ? (
                <>
                    <span className="invisible contents" aria-hidden="true">
                        {content}
                    </span>
                    <span className="pointer-events-none absolute inset-0 flex items-center justify-center">
                        <LoaderCircle
                            aria-hidden="true"
                            size={16}
                            className="animate-spin motion-reduce:animate-none"
                        />
                    </span>
                </>
            ) : (
                content
            )}
        </HeadlessButton>
    );
}
