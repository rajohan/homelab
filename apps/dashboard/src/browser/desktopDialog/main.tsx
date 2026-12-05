import {
    checkDesktopDialogInput,
    checkDesktopDialogOutput,
} from "@homelab/contracts/generated/httpValidators";
import { createRoot } from "react-dom/client";

import { ComputerConsentDialog } from "./ComputerConsentDialog";
import { DesktopDialog } from "./DesktopDialog";

// Only the packaged dialog document receives this host channel.
const host = (
    globalThis as typeof globalThis & {
        chrome: {
            webview: {
                /** Subscribe to presentation changes from the local shell. */
                addEventListener(
                    type: "message",
                    handler: (event: MessageEvent<unknown>) => void
                ): void;
                /** Return the user's choice for the displayed dialog revision. */
                postMessage(message: string): void;
            };
        };
    }
).chrome.webview;
const container = document.querySelector("#root");
if (!container) throw new Error("Missing desktop dialog root.");
const root = createRoot(container);
host.addEventListener("message", ({ data }) => {
    if (!checkDesktopDialogOutput(data)) {
        root.render(null);
        return;
    }
    if (data?.kind === "consent") {
        root.render(<ComputerConsentDialog state={data} send={send} />);
        return;
    }
    root.render(
        data && (
            <DesktopDialog
                key={data.kind}
                state={data}
                onAction={(action) =>
                    send(
                        action +
                            ":" +
                            (action === "dismiss" ? data.session : data.revision)
                    )
                }
            />
        )
    );
});
function send(message: string) {
    if (checkDesktopDialogInput(message)) host.postMessage(message);
}
send("ready");
