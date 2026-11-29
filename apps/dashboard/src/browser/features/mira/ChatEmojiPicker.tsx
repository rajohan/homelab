import { LoadingState, Popover } from "@homelab/ui";
import { Smile } from "lucide-react";
import { lazy, Suspense } from "react";

const Picker = lazy(() => import("emoji-picker-react"));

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
                <Suspense fallback={<LoadingState label="Loading emojis…" />}>
                    <Picker
                        className="mira-emoji-picker"
                        cssLayer="epr"
                        width="100%"
                        height="min(24rem, 48dvh)"
                        colorScheme="dark"
                        emojiStyle="native"
                        previewConfig={{ showPreview: false }}
                        autoFocusSearch={globalThis.matchMedia("(pointer: fine)").matches}
                        onEmojiClick={({ emoji }) => {
                            close();
                            onInsert(emoji);
                        }}
                    />
                </Suspense>
            )}
        </Popover>
    );
}
