import { Popover } from "@homelab/ui";
import { SmilePlus } from "lucide-react";

import { ReactionChoices } from "./ReactionChoices";

/**
 * Let the operator react to a message. With a mouse the button shows while the message is
 * hovered or focused; on touch it always shows.
 * @returns The message's "Add reaction" button and its popover, which closes once an emoji
 * is chosen and gives focus back to the button.
 */
export function ReactionPicker({
    given,
    onReact,
    anchor,
}: {
    /** The emoji the operator already gave the message. */
    readonly given: readonly string[];
    /** Give an emoji, or take back one already given. */
    readonly onReact: (emoji: string) => void;
    /** Where the popover opens: toward the message. */
    readonly anchor: "bottom start" | "bottom end";
}) {
    return (
        <Popover
            label="Add reaction"
            trigger={<SmilePlus size={20} aria-hidden="true" />}
            anchor={anchor}
            triggerClassName="pointer-fine:opacity-0 pointer-fine:group-focus-within:opacity-100 pointer-fine:group-hover:opacity-100 pointer-fine:data-open:opacity-100"
            panelClassName="w-[min(22rem,calc(100vw-1rem))] p-3 sm:p-3"
        >
            {({ close }) => (
                <ReactionChoices
                    given={given}
                    onReact={(emoji) => {
                        close();
                        onReact(emoji);
                    }}
                />
            )}
        </Popover>
    );
}
