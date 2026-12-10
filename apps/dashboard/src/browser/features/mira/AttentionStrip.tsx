import { Button } from "@homelab/ui";
import { ChevronUp } from "lucide-react";

import type { AttentionItem } from "./attention";

/**
 * The attention slot folded to one line: what needs the operator, how many more wait, and a
 * small button. The button opens the slot again and takes the item's main action, such as
 * a review; a question only opens, to be answered there.
 * @returns A line the height of a touch target, with a small button.
 */
export function AttentionStrip({
    item,
    more,
    onExpand,
}: {
    readonly item: AttentionItem;
    /** How many other items wait behind it. */
    readonly more: number;
    /** Open the slot; it takes focus unless the item's main action, such as a dialog, does. */
    readonly onExpand: (focus: boolean) => void;
}) {
    const main = item.open ? undefined : item.actions.at(-1);
    const open = item.open ?? main;
    return (
        <div className="flex min-h-11 items-center gap-2 border-b border-primary-700 bg-primary-800/40 ps-3 pe-2 text-sm">
            <span
                aria-hidden="true"
                className="size-2 shrink-0 rounded-full bg-amber-400 motion-safe:animate-pulse"
            />
            {item.picture}
            <span className="min-w-0 shrink-0 truncate font-medium text-primary-50">
                {item.title}
            </span>
            <span className="hidden min-w-0 truncate text-primary-300 @min-[26rem]/attention:inline">
                · {item.line}
            </span>
            {more > 0 && (
                <span className="shrink-0 rounded-full bg-primary-700 px-1.5 text-xs text-primary-200">
                    <span className="sr-only">and </span>+{more}
                    <span className="sr-only"> more</span>
                </span>
            )}
            <Button
                size="sm"
                variant="secondary"
                icon={open?.icon ?? ChevronUp}
                busy={main?.busy ?? false}
                {...(main?.busyLabel ? { busyLabel: main.busyLabel } : {})}
                disabled={main?.disabled ?? false}
                aria-expanded={false}
                className="ms-auto min-h-8 shrink-0 gap-1.5 px-2.5 py-1 text-xs sm:min-h-8"
                onClick={() => {
                    onExpand(!main);
                    main?.onClick();
                }}
            >
                {open?.label ?? "Open"}
            </Button>
        </div>
    );
}
