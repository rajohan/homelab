import { Button, IconButton, Switch } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Phone, X } from "lucide-react";
import { useState } from "react";

import { voiceModels } from "../voiceModels";

/** Keep the disclosure choices local until the caller deliberately starts a call.
 * @returns A compact set of switches and the call action in the header popover.
 */
export function CallSetup({
    start,
    close,
    hasHistory,
}: {
    readonly hasHistory: boolean;
    readonly start: (save: boolean, history: boolean) => void;
    readonly close: () => void;
}) {
    const catalog = useQuery(voiceModels);
    const [save, setSave] = useState(true);
    const [history, setHistory] = useState(hasHistory);
    const unsupported =
        !navigator.mediaDevices?.getUserMedia || typeof RTCPeerConnection === "undefined";
    let issue;
    if (unsupported) issue = "Calls need a secure browser with microphone access.";
    else if (catalog.data?.configured === false)
        issue = "OpenAI voice is not configured.";
    return (
        <section className="min-h-0 overflow-y-auto overscroll-contain">
            <header className="flex items-center gap-2 border-b border-primary-700 bg-surface-heading px-4 py-2">
                <Phone
                    size={17}
                    className="shrink-0 text-accent-300"
                    aria-hidden="true"
                />
                <strong className="grow text-sm font-semibold">Call Mira</strong>
                <IconButton
                    className="-me-1.5 size-9"
                    icon={X}
                    label="Cancel call"
                    onClick={close}
                />
            </header>
            {issue ? (
                <p className="p-4 text-sm text-primary-300">{issue}</p>
            ) : (
                <div className="grid gap-3 p-4">
                    {hasHistory && (
                        <Switch
                            label="Share last 8 messages"
                            checked={history}
                            onChange={setHistory}
                        />
                    )}
                    <Switch label="Save to chat" checked={save} onChange={setSave} />
                    <Button
                        fullWidth
                        icon={Phone}
                        onClick={() => {
                            close();
                            start(save, hasHistory && history);
                        }}
                    >
                        Start call
                    </Button>
                </div>
            )}
        </section>
    );
}
