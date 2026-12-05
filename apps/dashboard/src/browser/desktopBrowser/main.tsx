import {
    checkDesktopChromeInput,
    checkDesktopChromeOutput,
} from "@homelab/contracts/generated/httpValidators";
import { createRoot } from "react-dom/client";

import { BrowserChrome } from "./BrowserChrome";

const host = (
    globalThis as typeof globalThis & {
        chrome: {
            webview: {
                /** Deliver the actual selected tab, history and input state. */
                addEventListener(
                    type: "message",
                    handler: (event: MessageEvent<unknown>) => void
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
    if (!checkDesktopChromeOutput(data)) {
        root.render(null);
        return;
    }
    root.render(<BrowserChrome {...data} send={(command) => send({ command })} />);
});
new ResizeObserver(() => {
    const height = Math.ceil(element.getBoundingClientRect().height);
    if (height) send({ height });
}).observe(element);
function send(message: unknown) {
    if (checkDesktopChromeInput(message)) host.postMessage(message);
}
send({ ready: true });
