import { RefreshCw } from "lucide-react";
import type { ComponentProps } from "react";

import { LoadingDots } from "../Loading/LoadingDots";
import { Button } from "./Button";

/** Show progress for an explicit refresh while keeping the control's width stable.
 * @returns A refresh action that respects reduced motion and announces its pending label.
 */
export function RefreshButton({
    children,
    pending,
    pendingLabel = "Refreshing",
    disabled,
    ...props
}: Omit<ComponentProps<typeof Button>, "busy" | "busyLabel" | "children"> & {
    readonly children: string;
    readonly pending: boolean;
    readonly pendingLabel?: string;
}) {
    return (
        <Button
            variant="secondary"
            {...props}
            disabled={disabled || pending}
            aria-busy={pending || undefined}
            aria-label={pending ? pendingLabel : props["aria-label"]}
        >
            <RefreshCw
                size={16}
                aria-hidden="true"
                className={pending ? "shrink-0 motion-safe:animate-spin" : "shrink-0"}
            />
            {/* The width the pending label needs is kept free after the text, not around it. */}
            <span className="inline-grid items-center justify-items-start">
                <span className={`col-start-1 row-start-1 ${pending ? "invisible" : ""}`}>
                    {children}
                </span>
                <span
                    className={`col-start-1 row-start-1 ${pending ? "" : "invisible [&_*]:animate-none"}`}
                >
                    <LoadingDots label={pendingLabel} />
                </span>
            </span>
        </Button>
    );
}
