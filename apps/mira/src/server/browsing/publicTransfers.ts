import {
    checkBrowserFileInput,
    fetchBrowserFileLink,
} from "@homelab/contracts/miraBrowserFileScripts";
import type { CDPSession } from "puppeteer-core";

import { type BrowserDownloadFile, browserDownloadLimit } from "./downloadTransfer";

async function resolve(cdp: CDPSession, frameId: string, node: number) {
    const { executionContextId } = await cdp.send("Page.createIsolatedWorld", {
        frameId,
        worldName: "mira-file-transfer",
    });
    const { object } = await cdp.send("DOM.resolveNode", {
        backendNodeId: node,
        executionContextId,
    });
    if (!object.objectId) throw new Error("The selected file control is unavailable.");
    return object.objectId;
}

/** Assign only a host-staged attachment to the observed top-level file input.
 * @param cdp - Private connection to the selected page.
 * @param frameId - Revalidated top-level document.
 * @param node - One-use observed Chromium node.
 * @param file - Immutable file staged in the session's private directory.
 * @param origin - Website bound to the operator's observation.
 * @param clicked - A hidden field requires its visible label or a browser-confirmed native picker.
 * @returns Completion after Chromium accepts the assignment; delivery still requires observation.
 */
export async function publicUpload(
    cdp: CDPSession,
    frameId: string,
    node: number,
    file: string,
    origin: string,
    clicked?: "label" | "chooser"
): Promise<void> {
    const objectId = await resolve(cdp, frameId, node);
    try {
        const result = await cdp.send("Runtime.callFunctionOn", {
            objectId,
            returnByValue: true,
            arguments: [{ value: origin }, { value: clicked ?? null }],
            functionDeclaration: checkBrowserFileInput,
        });
        if (result.exceptionDetails || result.result.value !== true)
            throw new Error("The upload field or confirmed website changed.");
        await cdp.send("DOM.setFileInputFiles", { objectId, files: [file] });
    } finally {
        await cdp.send("Runtime.releaseObject", { objectId }).catch(() => {});
    }
}

/** Fetch a human-selected same-origin link without enabling ordinary browser downloads.
 * @param cdp - Private connection to the selected page.
 * @param frameId - Revalidated top-level document.
 * @param node - One-use observed anchor node.
 * @param origin - Website bound to the operator's observation.
 * @param signal - Current operation cancellation; the enclosing session closes Chromium on abort.
 * @param originalHref - URL of the exact link activated by the operator.
 * @param documentOnly - Limit a run-scoped chat download to a visible document link on its approved origin.
 * @returns At most 25 MiB of immutable bytes and a verified digest, never a website-selected path.
 */
export async function publicDownload(
    cdp: CDPSession,
    frameId: string,
    node: number,
    origin: string,
    signal: AbortSignal,
    originalHref?: string | null,
    documentOnly = false
): Promise<BrowserDownloadFile> {
    signal.throwIfAborted();
    const objectId = await resolve(cdp, frameId, node);
    try {
        const result = await cdp.send("Runtime.callFunctionOn", {
            objectId,
            awaitPromise: true,
            returnByValue: true,
            arguments: [
                { value: origin },
                { value: browserDownloadLimit },
                { value: originalHref ?? null },
                { value: documentOnly },
            ],
            functionDeclaration: fetchBrowserFileLink,
        });
        signal.throwIfAborted();
        const data: unknown = result.result.value;
        if (
            result.exceptionDetails ||
            typeof data !== "string" ||
            data.length > Math.ceil(browserDownloadLimit / 3) * 4
        )
            throw new Error(
                "Choose a file link on this website, without redirects, up to 25 MiB."
            );
        const bytes = Buffer.from(data, "base64");
        if (
            bytes.length === 0 ||
            bytes.length > browserDownloadLimit ||
            bytes.toString("base64") !== data
        )
            throw new Error("The browser returned an invalid file.");
        return {
            bytes,
            sha256: new Bun.CryptoHasher("sha256").update(bytes).digest("hex"),
        };
    } finally {
        await cdp.send("Runtime.releaseObject", { objectId }).catch(() => {});
    }
}
