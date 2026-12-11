import { ActionGroup, Button, FormField, Input } from "@homelab/ui";
import { useEffect, useRef, useState } from "react";

import type { BrowserStreamDialog } from "./browserStream";

/** Show the dialog a page waits in, and answer it when the operator has control.
 * @returns The page's message with its answers, or the message alone for a viewer.
 */
export function BrowserPageDialog({
    dialog,
    answer,
}: {
    readonly dialog: BrowserStreamDialog;
    readonly answer: ((accept: boolean, text: string | null) => void) | null;
}) {
    const [text, setText] = useState(dialog.value);
    const panel = useRef<HTMLElement>(null);
    const prompt = dialog.kind === "prompt";
    const reply = useRef({ answer, text, prompt });
    useEffect(() => {
        reply.current = { answer, text, prompt };
    });
    useEffect(() => {
        const element = panel.current;
        if (!element) return;
        // The answer the keyboard reaches first: the text of a prompt, else OK.
        const first = element.querySelector<HTMLElement>("input");
        (first ?? element.querySelector<HTMLElement>("[data-accept]"))?.focus({
            preventScroll: true,
        });
        const key = (event: KeyboardEvent) => {
            const current = reply.current;
            // A key that belongs to an input method's composition answers nothing.
            if (
                !current.answer ||
                event.isComposing ||
                (event.key !== "Escape" && event.key !== "Enter") ||
                // Enter on a button presses that button, also when it is Cancel.
                (event.key === "Enter" && event.target instanceof HTMLButtonElement)
            )
                return;
            event.stopPropagation();
            event.preventDefault();
            if (event.key === "Escape") current.answer(false, null);
            else current.answer(true, current.prompt ? current.text : null);
        };
        element.addEventListener("keydown", key);
        return () => element.removeEventListener("keydown", key);
    }, []);
    return (
        <section
            ref={panel}
            role="alertdialog"
            aria-label="Message from the page"
            data-browser-overlay=""
            className="pointer-events-auto absolute inset-x-2 top-1/4 z-20 mx-auto max-h-1/2 max-w-sm space-y-3 overflow-y-auto rounded-lg border border-primary-700 bg-surface-panel p-4 shadow-xl shadow-black/40"
        >
            <p className="text-xs break-all text-primary-400">
                {dialog.origin ? `${dialog.origin} says` : "The page says"}
            </p>
            <p className="text-sm whitespace-pre-wrap text-primary-100">
                {dialog.message || "The page asks for confirmation."}
            </p>
            {prompt && answer && (
                <FormField label="Answer">
                    <Input
                        maxLength={2000}
                        value={text}
                        onChange={(event) => setText(event.target.value)}
                    />
                </FormField>
            )}
            {answer ? (
                <ActionGroup>
                    {dialog.kind !== "alert" && (
                        <Button
                            size="sm"
                            variant="secondary"
                            onClick={() => answer(false, null)}
                        >
                            Cancel
                        </Button>
                    )}
                    <Button
                        size="sm"
                        data-accept=""
                        onClick={() => answer(true, prompt ? text : null)}
                    >
                        OK
                    </Button>
                </ActionGroup>
            ) : (
                <p className="text-xs text-primary-400">
                    The page waits for an answer. Take control to give one.
                </p>
            )}
        </section>
    );
}
