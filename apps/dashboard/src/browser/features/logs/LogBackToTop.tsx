import { Button } from "@homelab/ui";
import { ArrowUp } from "lucide-react";
import type { RefObject } from "react";

/**
 * Return to the newest loaded log entry without changing the feed or its filters.
 * @returns A toolbar shortcut that reserves its space while hidden at the top.
 */
export function LogBackToTop({
    viewport,
    visible,
}: {
    readonly viewport: RefObject<HTMLElement | null>;
    readonly visible: boolean;
}) {
    return (
        <Button
            variant="ghost"
            size="sm"
            icon={ArrowUp}
            title="Back to top"
            aria-label="Back to top"
            className={`min-w-11 px-2 text-xs ${visible ? "" : "invisible"}`}
            onClick={() => {
                const list = viewport.current;
                list?.focus({ preventScroll: true });
                list?.scrollTo({ top: 0, behavior: "instant" });
            }}
        >
            <span className="hidden @min-[36rem]/logs:inline">Back to top</span>
        </Button>
    );
}
