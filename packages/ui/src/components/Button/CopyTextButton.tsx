import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "./Button";
import { IconButton } from "./IconButton";

/**
 * Copy caller-owned text only on an explicit click, with accessible outcome feedback.
 * @param props - The text, accessible action label, optional icon-only presentation and
 * extra classes for the button.
 * @returns A reusable clipboard action; no text is persisted by this component.
 */
export function CopyTextButton({
    text,
    label,
    iconOnly = false,
    className,
}: {
    readonly text: string;
    readonly label: string;
    readonly iconOnly?: boolean;
    readonly className?: string | undefined;
}) {
    const [outcome, setOutcome] = useState<{ text: string; copied: boolean }>();
    useEffect(() => {
        if (!outcome?.copied) return;
        const timer = setTimeout(() => setOutcome(undefined), 1500);
        return () => clearTimeout(timer);
    }, [outcome]);
    const state =
        outcome?.text === text ? (outcome.copied ? "copied" : "unavailable") : "idle";
    async function copy(): Promise<void> {
        try {
            if (navigator.clipboard) await navigator.clipboard.writeText(text);
            else {
                // LAN previews can run on HTTP. Use the native copy event under the same user gesture.
                let written = false;
                const onCopy = (event: ClipboardEvent) => {
                    if (!event.clipboardData) return;
                    event.clipboardData.setData("text/plain", text);
                    event.preventDefault();
                    event.stopImmediatePropagation();
                    written = true;
                };
                document.addEventListener("copy", onCopy, true);
                try {
                    document.execCommand("copy");
                } finally {
                    document.removeEventListener("copy", onCopy, true);
                }
                if (!written) throw new Error("Clipboard unavailable");
            }
            setOutcome({ text, copied: true });
        } catch {
            setOutcome({ text, copied: false });
        }
    }
    const feedback = state === "copied" ? "Copied" : "Copy unavailable";
    const accessibleLabel =
        state === "idle" ? label : `${label} (${feedback.toLowerCase()})`;
    const Icon = state === "copied" ? Check : Copy;
    return (
        <>
            {iconOnly ? (
                <IconButton
                    icon={Icon}
                    label={accessibleLabel}
                    onClick={() => void copy()}
                    className={className}
                />
            ) : (
                <Button
                    variant="secondary"
                    size="sm"
                    aria-label={accessibleLabel}
                    className={className}
                    onClick={() => void copy()}
                >
                    <Icon aria-hidden="true" className="size-4" />
                    {state === "idle" ? "Copy" : feedback}
                </Button>
            )}
            <output className="sr-only">
                {state === "copied" && `${label}: copied.`}
                {state === "unavailable" &&
                    "Copy unavailable. Select the text and copy it manually."}
            </output>
        </>
    );
}
