import type { UseQueryResult } from "@tanstack/react-query";
import { RotateCw } from "lucide-react";
import { type ReactNode, useId, useLayoutEffect, useRef, useState } from "react";

import { Button } from "../Button/Button";
import { ErrorNotice } from "./ErrorNotice";

type RetryProps =
    | {
          readonly query: Pick<UseQueryResult, "error" | "isFetching" | "refetch">;
          readonly source?: string | undefined;
          readonly onRetry?: () => void;
          readonly children?: ReactNode;
      }
    | {
          readonly busy: boolean;
          readonly onRetry: () => void;
          readonly children: ReactNode;
      };

/** Keep the action outside the live region so progress does not repeat the alert.
 * @param props - A failed query or a notice with an explicit retry handler.
 * @returns A retry beside the notice or a full-width button in narrow panels.
 */
export function RetryNotice(props: RetryProps) {
    // A new initial fetch clears the query error until a response arrives.
    // Keep the last alert in place while the focused button shows progress.
    const notice = useId();
    const action = useRef<HTMLButtonElement>(null);
    useLayoutEffect(() => {
        const button = action.current;
        if (!button) return;
        // When a retry succeeds, preserve keyboard navigation in this panel. A new
        // file, dialog or deliberate focus move takes precedence over this fallback.
        return () => {
            const doc = button.ownerDocument;
            if (doc.activeElement !== button) return;
            const region = button.closest<HTMLElement>(
                '[data-ui="popup"]:popover-open,section[tabindex="0"],[data-ui="overlay-body"][tabindex="0"],[role="log"][tabindex="0"]'
            );
            if (region)
                queueMicrotask(() => {
                    if (
                        !button.isConnected &&
                        region.isConnected &&
                        doc.activeElement === doc.body
                    )
                        region.focus({ preventScroll: true });
                });
        };
    }, []);
    const error = "query" in props ? props.query.error : null;
    const [lastError, setLastError] = useState(error);
    if (error && error !== lastError) setLastError(error);
    const busy = "query" in props ? props.query.isFetching : props.busy;
    const onRetry =
        "query" in props
            ? (props.onRetry ??
              (() => void props.query.refetch({ cancelRefetch: false })))
            : props.onRetry;
    return (
        <div className="@container/retry min-w-0 shrink-0">
            <div className="grid items-center gap-3 @min-[34rem]/retry:grid-cols-[minmax(0,1fr)_auto] [@media(max-height:25rem)]:@min-[28rem]/retry:grid-cols-[minmax(0,1fr)_auto]">
                <div id={notice} className="min-w-0">
                    {props.children ?? (
                        <ErrorNotice
                            error={error ?? lastError}
                            source={"query" in props ? props.source : undefined}
                        />
                    )}
                </div>
                <Button
                    ref={action}
                    aria-describedby={notice}
                    icon={RotateCw}
                    busy={busy}
                    busyLabel="Checking…"
                    onClick={onRetry}
                >
                    Try again
                </Button>
            </div>
        </div>
    );
}
