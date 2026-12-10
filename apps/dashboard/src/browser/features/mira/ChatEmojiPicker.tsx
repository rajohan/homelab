import { Popover } from "@homelab/ui";
import { Smile } from "lucide-react";

import { EmojiPickerPanel } from "./EmojiPickerPanel";

/** Insert a native emoji into the draft at its current selection.
 * @returns An anchored picker shared by web and Windows chat.
 */
export function ChatEmojiPicker({
    onInsert,
    disabled,
}: {
    readonly onInsert: (value: string) => void;
    readonly disabled: boolean;
}) {
    return (
        <Popover
            label="Insert emoji"
            trigger={<Smile size={18} aria-hidden="true" />}
            anchor="top start"
            disabled={disabled}
            panelClassName="w-[min(22rem,calc(100vw-1rem))] p-0 sm:p-0"
        >
            {({ close }) => (
                <EmojiPickerPanel
                    onPick={(emoji) => {
                        close();
                        onInsert(emoji);
                    }}
                />
            )}
        </Popover>
    );
}
