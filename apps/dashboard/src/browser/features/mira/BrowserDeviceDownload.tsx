import { httpOperations } from "@homelab/contracts/generated/http";
import { checkBrowserDownloadInput } from "@homelab/contracts/generated/httpValidators";
import {
    browserDownloadName,
    type MiraBrowserFileRequest,
} from "@homelab/contracts/miraBrowser";
import { Button, ErrorNotice, IconButton } from "@homelab/ui";
import { IdentityError } from "@homelab/ui/identity/client";
import { Download, MessageSquarePlus, X } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import { useOperation } from "../operations/useOperation";
import { attachBrowserFile } from "./attachBrowserFile";
import { verifiedBrowserRequest } from "./verifiedBrowserRequest";

/** Hand a clicked remote file to this client's download manager without importing it into chat.
 * @returns Brief progress and a download link for browsers that require another user gesture.
 */
export function BrowserDeviceDownload({
    accessId,
    epoch,
    request,
    automatic,
    onClose,
}: {
    readonly accessId: string;
    readonly epoch: string;
    readonly request: MiraBrowserFileRequest;
    readonly automatic: boolean;
    readonly onClose: () => void;
}) {
    const identity = useIdentityClient();
    const [started, setStarted] = useState(automatic);
    const [result, setResult] = useState<
        { url: string; file: File; fileId: string } | { error: Error } | null
    >(null);
    const attach = useOperation((download: { file: File; fileId: string }, signal) =>
        attachBrowserFile(download.file, download.fileId, accessId, epoch, signal)
    );
    const name = browserDownloadName(request.suggestedName) ?? "download";
    useEffect(() => {
        if (!started) return;
        const lifetime = new AbortController();
        let resource: string | undefined;
        const receive = async () => {
            const download = {
                observationId: request.observationId,
                ref: request.ref,
                origin: request.origin,
                name,
            };
            if (!checkBrowserDownloadInput(download))
                throw new Error("Invalid browser download.");
            const route = httpOperations.browserDownload;
            const url =
                route.path +
                "?" +
                new URLSearchParams({ id: accessId, epoch }).toString();
            const response = await verifiedBrowserRequest(
                identity,
                (signal) =>
                    fetch(url, {
                        method: route.method,
                        credentials: "same-origin",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(download),
                        signal,
                    }),
                lifetime.signal
            );
            if (!response.ok) throw new Error("Download unavailable.");
            const file = await response.blob();
            lifetime.signal.throwIfAborted();
            resource = URL.createObjectURL(file);
            const link = document.createElement("a");
            link.href = resource;
            link.download = name;
            document.body.append(link);
            link.click();
            link.remove();
            setResult({
                url: resource,
                file: new File([file], name, { type: file.type }),
                fileId: crypto.randomUUID(),
            });
        };
        // A Strict Mode probe mount must not dispatch an irreversible file transfer.
        const timer = setTimeout(
            () =>
                void receive().catch((error: unknown) => {
                    if (lifetime.signal.aborted) return;
                    setResult({
                        error:
                            error instanceof IdentityError && error.code === "CANCELLED"
                                ? error
                                : new Error(
                                      "Download unavailable. Click the file on the page to try again."
                                  ),
                    });
                }),
            0
        );
        return () => {
            clearTimeout(timer);
            lifetime.abort();
            if (resource) URL.revokeObjectURL(resource);
        };
    }, [
        accessId,
        epoch,
        identity,
        name,
        request.observationId,
        request.origin,
        request.ref,
        started,
    ]);
    const url = result && "url" in result ? result.url : null;
    const dismiss = useEffectEvent(onClose);
    useEffect(() => {
        if (!url || attach.isPending || attach.error) return;
        const timer = setTimeout(dismiss, 60_000);
        return () => clearTimeout(timer);
    }, [url, attach.isPending, attach.error]);
    const error = result && "error" in result ? result.error : null;
    return (
        <div
            data-browser-overlay=""
            className="shrink-0 space-y-2 border-b border-primary-700 bg-surface-panel px-3 py-2 text-sm"
        >
            <div className="flex items-center gap-2">
                <Download size={16} aria-hidden="true" className="shrink-0" />
                {url ? (
                    <a
                        href={url}
                        download={name}
                        className="min-w-0 flex-1 truncate hover:text-accent-300"
                        title={`Download ${name} again`}
                    >
                        {name}
                    </a>
                ) : (
                    <output className="min-w-0 flex-1 truncate" title={name}>
                        {started && !error ? `Downloading ${name}…` : name}
                    </output>
                )}
                {!started && (
                    <Button icon={Download} size="sm" onClick={() => setStarted(true)}>
                        Download
                    </Button>
                )}
                {result &&
                    "file" in result &&
                    (attach.isSuccess ? (
                        <output>Saved to chat</output>
                    ) : (
                        <Button
                            icon={MessageSquarePlus}
                            size="sm"
                            variant="secondary"
                            busy={attach.isPending}
                            onClick={() =>
                                attach.mutate({
                                    file: result.file,
                                    fileId: result.fileId,
                                })
                            }
                        >
                            Save to chat
                        </Button>
                    ))}
                <IconButton
                    size="sm"
                    label="Dismiss download"
                    icon={X}
                    onClick={onClose}
                />
            </div>
            {error && <ErrorNotice error={error} />}
            {attach.error && <ErrorNotice error={attach.error} />}
        </div>
    );
}
