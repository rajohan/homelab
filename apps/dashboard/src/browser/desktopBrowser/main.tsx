import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
import { createRoot } from "react-dom/client";

import { BrowserChrome } from "./BrowserChrome";

const host = (
    globalThis as typeof globalThis & {
        chrome: {
            webview: {
                /** Deliver the actual selected tab, history and input state. */
                addEventListener(
                    type: "message",
                    handler: (
                        event: MessageEvent<{
                            tabs: MiraBrowserTabs;
                            busy: boolean;
                            downloads: boolean;
                            warning?: string;
                            focusAddress: number;
                            documentId: string;
                            deviceToolbar: boolean;
                        }>
                    ) => void
                ): void;
                /** Return a bounded navigation or layout request to the local window. */
                postMessage(message: unknown): void;
            };
        };
    }
).chrome.webview;
const element = document.querySelector("#root");
if (!element) throw new Error("Browser controls are unavailable.");
const root = createRoot(element);
host.addEventListener("message", ({ data }) => {
    root.render(
        <BrowserChrome {...data} send={(command) => host.postMessage({ command })} />
    );
});
new ResizeObserver(() => {
    const height = Math.ceil(element.getBoundingClientRect().height);
    if (height) host.postMessage({ height });
}).observe(element);
host.postMessage({ ready: true });
