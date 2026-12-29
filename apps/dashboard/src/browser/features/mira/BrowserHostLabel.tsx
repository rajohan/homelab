import type { MiraBrowserConsole } from "@homelab/contracts/miraBrowser";
import { Button, ConfirmDialog } from "@homelab/ui";
import { ArrowRight, Monitor, Server } from "lucide-react";
import { useState } from "react";

import { useDesktopState } from "./useDesktopState";

type Switch = NonNullable<MiraBrowserConsole["switchToPc"]>;

/** Show the live browser host and offer a fresh session on this PC when available.
 * @returns A placement label and the operator's confirmation of the exact tabs to reopen.
 */
export function BrowserHostLabel({
    windows,
    direct,
    offer,
    onSwitch,
}: {
    readonly windows: boolean;
    readonly direct: boolean;
    readonly offer: Switch | undefined;
    readonly onSwitch: (selection: Switch) => Promise<void>;
}) {
    const [selection, setSelection] = useState<Switch>();
    const desktop = useDesktopState(Boolean(offer));
    const available =
        offer &&
        !desktop.isError &&
        desktop.data?.nativeBrowser &&
        desktop.data.computerId === offer.computerId
            ? offer
            : undefined;
    const changed =
        selection !== undefined &&
        (!available ||
            available.id !== selection.id ||
            available.epoch !== selection.epoch ||
            available.computerId !== selection.computerId ||
            available.tabs.selected !== selection.tabs.selected ||
            available.tabs.urls.length !== selection.tabs.urls.length ||
            available.tabs.urls.some((url, i) => url !== selection.tabs.urls[i]));
    const HostIcon = windows ? Monitor : Server;
    return (
        <>
            {available ? (
                <Button
                    variant="secondary"
                    size="sm"
                    icon={Server}
                    title="Switch from server streaming to Direct on this PC"
                    aria-label="Server · Stream. Switch to Direct on this PC"
                    className="min-h-9 gap-1 px-2 text-xs"
                    onClick={() => setSelection(available)}
                >
                    <span>
                        <span className="@max-[26rem]/navigation:sr-only">Server · </span>
                        Stream
                    </span>
                    <ArrowRight aria-hidden="true" size={14} />
                    Direct
                </Button>
            ) : (
                <span
                    title={
                        windows
                            ? "Running on your paired Windows PC"
                            : "Running on the server"
                    }
                    className="inline-flex shrink-0 items-center gap-1 px-1 text-xs font-medium text-primary-300"
                >
                    <HostIcon size={14} aria-hidden="true" />
                    <span className="sr-only">Browser host: </span>
                    {windows ? "Windows PC" : "Server"} · {direct ? "Direct" : "Stream"}
                </span>
            )}
            {selection && (
                <ConfirmDialog
                    title="Switch to this PC?"
                    description="This closes the server browser and reopens the tabs below on this PC. Sign-ins, form entries and history won’t transfer."
                    confirmLabel="Switch to PC"
                    variant="primary"
                    confirmDisabled={changed}
                    onClose={() => setSelection(undefined)}
                    onConfirm={() => onSwitch(selection)}
                >
                    <ol className="max-h-48 divide-y divide-primary-700 overflow-y-auto rounded-lg border border-primary-700 bg-primary-900 text-sm">
                        {selection.tabs.urls.map((url, index) => (
                            <li key={index} className="flex items-start gap-2 px-3 py-2">
                                <span aria-hidden="true" className="text-primary-400">
                                    {index + 1}
                                </span>
                                <bdi dir="ltr" className="min-w-0 wrap-anywhere">
                                    {url ?? "New tab"}
                                </bdi>
                            </li>
                        ))}
                    </ol>
                    {changed && (
                        <p role="alert" className="text-sm text-amber-300">
                            The tabs or PC changed. Cancel and check again.
                        </p>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
