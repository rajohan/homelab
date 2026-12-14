import { Button, IconButton } from "@homelab/ui";
import { ChevronUp } from "lucide-react";
import type { Ref } from "react";

import type { AttentionItem } from "./attention";

/**
 * The attention slot folded to one line: what needs the operator, how many more wait, and
 * small buttons. An item whose main action is its primary one, such as a review, offers
 * that action beside a button that only opens the slot again, which works while the action
 * waits or is busy. Any other item, a question or a sign-in under way, has the one button
 * that opens the slot, so folding it never takes an action such as cancelling.
 * @returns A line the height of a touch target, with small buttons.
 */
export function AttentionStrip({
    item,
    more,
    onExpand,
    openRef,
}: {
    readonly openRef: Ref<HTMLButtonElement>;
    readonly item: AttentionItem;
    /** How many other items wait behind it. */
    readonly more: number;
    /** Open the slot; it takes focus unless the item's main action, such as a dialog, does. */
    readonly onExpand: (focus: boolean) => void;
}) {
    const last = item.open ? undefined : item.actions.at(-1);
    const main = last && (last.variant ?? "primary") === "primary" ? last : undefined;
    const compact = "shrink-0 gap-1.5 px-2.5 py-1 text-xs";
    return (
        <div className="flex min-h-11 items-center gap-2 border-b border-primary-700 bg-primary-800/40 ps-3 pe-2 text-sm">
            <span
                aria-hidden="true"
                className="size-2 shrink-0 rounded-full bg-amber-400 motion-safe:animate-pulse"
            />
            {item.picture}
            <span className="min-w-0 truncate font-medium text-primary-50">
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
            {main ? (
                <div className="ms-auto flex shrink-0 items-center gap-1">
                    <Button
                        size="sm"
                        variant="secondary"
                        icon={main.icon}
                        busy={main.busy ?? false}
                        {...(main.busyLabel ? { busyLabel: main.busyLabel } : {})}
                        disabled={main.disabled ?? false}
                        className={compact}
                        onClick={() => {
                            onExpand(false);
                            main.onClick();
                        }}
                    >
                        {main.label}
                    </Button>
                    <IconButton
                        icon={ChevronUp}
                        label="Open"
                        ref={openRef}
                        aria-expanded={false}
                        className="sm:size-9"
                        onClick={() => onExpand(true)}
                    />
                </div>
            ) : (
                <Button
                    size="sm"
                    variant="secondary"
                    icon={item.open?.icon ?? ChevronUp}
                    ref={openRef}
                    aria-expanded={false}
                    className={`ms-auto ${compact}`}
                    onClick={() => onExpand(true)}
                >
                    {item.open?.label ?? "Open"}
                </Button>
            )}
        </div>
    );
}
