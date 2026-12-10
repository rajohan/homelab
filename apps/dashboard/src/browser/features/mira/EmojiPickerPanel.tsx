import { LoadingState } from "@homelab/ui";
import { lazy, Suspense } from "react";

const Picker = lazy(() => import("emoji-picker-react"));

/** Choose any native emoji, searching or browsing by category.
 * @returns The full picker, loaded on first use, shared by the composer and reactions.
 */
export function EmojiPickerPanel({
    onPick,
}: {
    readonly onPick: (emoji: string) => void;
}) {
    return (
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
                onEmojiClick={({ emoji }) => onPick(emoji)}
            />
        </Suspense>
    );
}
