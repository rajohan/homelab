import { httpOperations } from "@homelab/contracts/generated/http";
import type { HttpContracts } from "@homelab/contracts/generated/http";
import {
    browserClipboard,
    browserViewerClipboard,
} from "@homelab/contracts/generated/httpValidators";
import { ActionGroup, Button, FormField, Notice, Textarea } from "@homelab/ui";
import { ClipboardPaste, X } from "lucide-react";
import {
    type KeyboardEvent as ReactKeyboardEvent,
    type RefObject,
    useEffect,
    useRef,
    useState,
} from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import { pagePictureAsPng } from "./browserPicture";

type Command = HttpContracts["browserClipboard"]["input"];

export interface BrowserClipboardControls {
    readonly copySelection: () => void;
    readonly copyLink: (url: string) => void;
    /** Copy an image the page shows, or its address when the image cannot be read. */
    readonly copyImage: (url: string) => void;
    readonly paste: () => void;
    readonly selectAll: () => void;
}

/** Connect operator copy/paste gestures to the current browser controller generation.
 * @returns Clipboard controls and a plain-text fallback when local clipboard permission is unavailable.
 */
export function BrowserClipboard({
    target,
    keyboard,
    accessId,
    epoch,
    displayedPage,
    onControlsChange,
}: {
    readonly target: RefObject<HTMLElement | null>;
    /** A second element that takes the operator's keys for the page, beside the target. */
    readonly keyboard?: RefObject<HTMLElement | null>;
    readonly accessId: string;
    readonly epoch: string;
    readonly displayedPage?: { tabId: string; documentId: string };
    readonly onControlsChange: (controls: BrowserClipboardControls | null) => void;
}) {
    const identity = useIdentityClient();
    const sendText = useRef<((text: string) => void) | null>(null);
    const field = useRef<HTMLTextAreaElement>(null);
    const closeButton = useRef<HTMLButtonElement>(null);
    const [sending, setSending] = useState(false);
    const [message, setMessage] = useState("");
    const [fallback, setFallback] = useState<"copy" | "paste" | "error" | null>(null);
    const [text, setText] = useState("");
    useEffect(() => {
        (field.current ?? closeButton.current)?.focus({ preventScroll: true });
        if (field.current?.readOnly) field.current.select();
    }, [fallback]);
    useEffect(() => {
        const element = target.current;
        if (!element) return;
        const sources = keyboard?.current ? [element, keyboard.current] : [element];
        const lifetime = new AbortController();
        let awaitingPaste: ReturnType<typeof setTimeout> | undefined;
        let busy = false;
        const transfer = async (command: Command) => {
            lifetime.signal.throwIfAborted();
            const operation = displayedPage ? browserViewerClipboard : browserClipboard;
            const payload = displayedPage
                ? { kind: "clipboard", ...displayedPage, command }
                : command;
            if (!operation.checkInput(payload))
                throw new Error("Invalid clipboard message.");
            const route = httpOperations[operation.name];
            const url = new URL(route.path, location.href);
            url.searchParams.set("id", accessId);
            url.searchParams.set("epoch", epoch);
            const request = (signal: AbortSignal) =>
                fetch(url, {
                    method: route.method,
                    credentials: "same-origin",
                    cache: "no-store",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify(payload),
                    signal,
                });
            // The Windows browser asks for the sign-in to be verified anew before it
            // takes input beside Mira's work.
            const response = displayedPage
                ? await identity.verifiedOperation(
                      async (active) => {
                          const reply = await request(
                              AbortSignal.any([active, lifetime.signal])
                          );
                          if (reply.status === 412) throw new Error("STEP_UP_REQUIRED");
                          return reply;
                      },
                      (error) =>
                          error instanceof Error && error.message === "STEP_UP_REQUIRED",
                      lifetime.signal
                  )
                : await request(lifetime.signal);
            const result: unknown = await response.json();
            if (!operation.checkOutput(result))
                throw new Error("Invalid clipboard response.");
            lifetime.signal.throwIfAborted();
            if (!response.ok || !result.ok)
                throw new Error("Clipboard transfer did not finish.");
            return result;
        };
        const selection = async () => {
            const reply = await transfer({ kind: "copy" });
            if (!("text" in reply)) throw new Error("Invalid clipboard response.");
            return reply.text;
        };
        const perform = async (operation: () => Promise<void>) => {
            if (lifetime.signal.aborted || busy) return;
            busy = true;
            try {
                await operation();
            } catch {
                if (!lifetime.signal.aborted) {
                    setText("");
                    setFallback("error");
                    setMessage(
                        "Clipboard transfer failed. Check the browser before retrying or selecting less text."
                    );
                }
            } finally {
                busy = false;
            }
        };
        const send = async (value: string) => {
            await transfer({ kind: "paste", text: value });
            if (lifetime.signal.aborted) return;
            setFallback(null);
            setText("");
            setMessage("Pasted into browser.");
            element.focus({ preventScroll: true });
        };
        const write = async (
            result: Promise<string>,
            done = "Copied to your clipboard."
        ) => {
            try {
                if (
                    typeof navigator.clipboard?.write === "function" &&
                    typeof ClipboardItem !== "undefined"
                ) {
                    // Keep the write in the original gesture. A browser may deny permission
                    // before it ever consumes the promised ClipboardItem.
                    const data = result.then(
                        (value) => new Blob([value], { type: "text/plain" })
                    );
                    void data.catch(() => {});
                    await navigator.clipboard.write([
                        new ClipboardItem({ "text/plain": data }),
                    ]);
                } else {
                    const value = await result;
                    lifetime.signal.throwIfAborted();
                    await navigator.clipboard.writeText(value);
                }
                if (lifetime.signal.aborted) return;
                setMessage(done);
                setFallback(null);
                setText("");
            } catch {
                const value = await result;
                if (lifetime.signal.aborted) return;
                setText(value);
                setFallback("copy");
                setMessage("Copy this text to your clipboard");
            }
        };
        const copy = () => write(selection());
        const copyImage = async (address: string) => {
            // The picture is promised to the clipboard within the gesture. Its bytes
            // arrive later, redrawn as the PNG every clipboard takes.
            const picture = transfer({ kind: "image", url: address }).then((reply) => {
                if (!("image" in reply)) throw new Error("Invalid clipboard response.");
                return pagePictureAsPng(reply.image);
            });
            void picture.catch(() => {});
            try {
                if (
                    typeof navigator.clipboard?.write !== "function" ||
                    typeof ClipboardItem === "undefined"
                )
                    throw new Error("This browser copies no images.");
                await navigator.clipboard.write([
                    new ClipboardItem({ "image/png": picture }),
                ]);
            } catch {
                if (lifetime.signal.aborted) return;
                // An image that cannot be read, or is too large, is copied by its address.
                await write(
                    Promise.resolve(address),
                    "The image could not be copied. Its address is on your clipboard."
                );
                return;
            }
            if (lifetime.signal.aborted) return;
            setMessage("Image copied to your clipboard.");
            setFallback(null);
            setText("");
        };
        const selectAll = async () => {
            await transfer({ kind: "select" });
            if (!lifetime.signal.aborted) element.focus({ preventScroll: true });
        };
        const offerPaste = () => {
            if (!lifetime.signal.aborted) {
                setText("");
                setFallback("paste");
                setMessage("Text to paste into the remote browser");
            }
        };
        const paste = async () => {
            let value;
            try {
                value = await navigator.clipboard.readText();
            } catch {
                offerPaste();
                return;
            }
            if (value) await send(value);
            else offerPaste();
        };
        const key = (event: KeyboardEvent) => {
            if (!event.isTrusted || (!event.ctrlKey && !event.metaKey) || event.altKey)
                return;
            const name = event.key.toLowerCase();
            if (name === "c" && !event.shiftKey) {
                event.preventDefault();
                event.stopImmediatePropagation();
                if (!event.repeat) void perform(copy);
            }
            if (name === "v") {
                // Let the local browser emit its native paste event; the page must not get the key.
                event.stopImmediatePropagation();
                if (event.repeat) {
                    event.preventDefault();
                    return;
                }
                // Some browsers do not dispatch paste on a canvas. Only offer manual entry if
                // this specific paste gesture never produced clipboard text.
                clearTimeout(awaitingPaste);
                awaitingPaste = setTimeout(() => {
                    if (
                        !busy &&
                        sources.some((source) => source.contains(document.activeElement))
                    )
                        offerPaste();
                }, 1000);
            }
        };
        const pasted = (event: ClipboardEvent) => {
            if (!event.isTrusted) return;
            event.preventDefault();
            event.stopImmediatePropagation();
            clearTimeout(awaitingPaste);
            const value = event.clipboardData?.getData("text/plain");
            if (value) void perform(() => send(value));
            else offerPaste();
        };
        for (const source of sources) {
            source.addEventListener("keydown", key, true);
            source.addEventListener("paste", pasted, true);
        }
        sendText.current = (value) =>
            void perform(async () => {
                setSending(true);
                try {
                    await send(value);
                } finally {
                    setSending(false);
                }
            });
        onControlsChange({
            copySelection: () => void perform(copy),
            copyLink: (link) => void perform(() => write(Promise.resolve(link))),
            copyImage: (link) => void perform(() => copyImage(link)),
            paste: () => void perform(paste),
            selectAll: () => void perform(selectAll),
        });
        return () => {
            clearTimeout(awaitingPaste);
            sendText.current = null;
            lifetime.abort();
            onControlsChange(null);
            for (const source of sources) {
                source.removeEventListener("keydown", key, true);
                source.removeEventListener("paste", pasted, true);
            }
        };
    }, [target, keyboard, accessId, epoch, displayedPage, onControlsChange, identity]);
    if (!fallback) return <output className="sr-only">{message}</output>;
    // Native maxLength silently cuts pasted text before the operator can review it.
    const invalidPaste =
        fallback === "paste" && !browserClipboard.checkInput({ kind: "paste", text });
    const close = () => {
        setFallback(null);
        setText("");
        setMessage("");
        target.current?.focus({ preventScroll: true });
    };
    const dismiss = (event: ReactKeyboardEvent) => {
        if (event.key === "Escape") {
            event.stopPropagation();
            close();
        }
    };
    return (
        <section
            data-browser-overlay=""
            aria-label="Browser clipboard"
            className="pointer-events-auto absolute inset-x-2 bottom-2 mx-auto max-h-[calc(100%-1rem)] max-w-sm space-y-2 overflow-y-auto rounded-lg border border-primary-700 bg-surface-panel p-3 shadow-xl shadow-black/40"
        >
            {fallback === "error" ? (
                <Notice tone="danger">{message}</Notice>
            ) : (
                <FormField
                    label={message}
                    error={
                        invalidPaste ? "Text too long. Shorten it to paste." : undefined
                    }
                >
                    <Textarea
                        ref={field}
                        onKeyDown={dismiss}
                        value={text}
                        readOnly={fallback === "copy" || sending}
                        onChange={(event) => setText(event.target.value)}
                    />
                </FormField>
            )}
            <ActionGroup>
                <Button
                    ref={closeButton}
                    onKeyDown={dismiss}
                    icon={X}
                    size="sm"
                    variant="secondary"
                    onClick={close}
                >
                    Close
                </Button>
                {fallback === "paste" && (
                    <Button
                        icon={ClipboardPaste}
                        size="sm"
                        busy={sending}
                        onKeyDown={dismiss}
                        disabled={!text || invalidPaste}
                        onClick={() => sendText.current?.(text)}
                    >
                        Paste into browser
                    </Button>
                )}
            </ActionGroup>
        </section>
    );
}
