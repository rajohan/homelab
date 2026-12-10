import { Popover } from "@homelab/ui";
import { SmilePlus } from "lucide-react";

import { ReactionChoices } from "./ReactionChoices";

/**
 * Let the operator react to a message. The button always shows, beside the message's other
 * actions, so it never leaves an empty gap under a message.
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
