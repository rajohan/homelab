import type { HttpContracts } from "@homelab/contracts/generated/http";
import type { BrowserViewport } from "@homelab/contracts/miraBrowserViewport";
import { IconButton } from "@homelab/ui";
import { CodeXml, Download, MessageSquarePlus, MonitorSmartphone } from "lucide-react";
import { useLayoutEffect, useRef } from "react";

import { BrowserNavigation } from "../browserControls/BrowserNavigation";
import { BrowserViewportToolbar } from "../browserControls/BrowserViewportToolbar";

export type BrowserChromeCommand = Extract<
    HttpContracts["desktopChrome"]["input"],
    { command: unknown }
>["command"];

/** Display the paired PC's actual tabs using the same controls as the chat browser.
 * @returns The trusted navigation surface above the independent website WebView.
 */
export function BrowserChrome({
    tabs,
    send,
    busy,
    downloads,
    warning,
    focusAddress,
    documentId,
    deviceToolbar,
}: {
    readonly send: (command: BrowserChromeCommand) => void;
} & HttpContracts["desktopChrome"]["output"]) {
    const field = useRef<HTMLInputElement>(null);
    const toggleDeviceToolbar = () =>
        send({ action: "deviceToolbar", tabId: tabs.selectedId });
    function setViewport(viewport: BrowserViewport) {
        send({ action: "setViewport", tabId: tabs.selectedId, documentId, viewport });
    }
    useLayoutEffect(() => {
        if (focusAddress) {
            field.current?.focus();
            field.current?.select();
        }
    }, [focusAddress]);
    return (
        <>
            <BrowserNavigation
                tabs={tabs}
                control
                busy={busy}
                field={field}
                onCommand={send}
                windowControls={null}
                menu={
                    <>
                        {downloads && (
                            <IconButton
                                size="sm"
                                icon={MessageSquarePlus}
                                label="Save file to chat"
                                disabled={busy}
                                onClick={() =>
                                    send({ action: "saveToChat", tabId: tabs.selectedId })
                                }
                            />
                        )}
                        {downloads && (
                            <IconButton
                                size="sm"
                                icon={Download}
                                label="Downloads (Ctrl+J)"
                                disabled={busy}
                                onClick={() =>
                                    send({ action: "downloads", tabId: tabs.selectedId })
                                }
                            />
                        )}
                        <IconButton
                            size="sm"
                            icon={MonitorSmartphone}
                            label="Responsive view (Ctrl+Shift+M)"
                            aria-pressed={deviceToolbar}
                            disabled={busy}
                            onClick={toggleDeviceToolbar}
                        />
                        <IconButton
                            size="sm"
                            icon={CodeXml}
                            label="Open DevTools (F12)"
                            disabled={busy}
                            onClick={() =>
                                send({ action: "devtools", tabId: tabs.selectedId })
                            }
                        />
                    </>
                }
            />
            {deviceToolbar && (
                <BrowserViewportToolbar
                    key={JSON.stringify(tabs.viewport)}
                    current={tabs.viewport ?? { mode: "auto" }}
                    nativePicker
                    disabled={busy}
                    apply={setViewport}
                    match={() =>
                        send({
                            action: "matchViewport",
                            tabId: tabs.selectedId,
                            documentId,
                        })
                    }
                    close={toggleDeviceToolbar}
                />
            )}
            {warning && (
                <output className="block bg-primary-800 px-3 py-1 text-xs text-amber-300">
                    {warning}
                </output>
            )}
        </>
    );
}
