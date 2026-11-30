import { sampleBrowserFileGesture as sample } from "@homelab/contracts/miraBrowserFileScripts";
import type { CDPSession } from "puppeteer-core";
import * as v from "valibot";

import type { BrowserGrant } from "./policy";
import { publicDocument } from "./publicPage";

type Doc = Awaited<ReturnType<typeof publicDocument>>;
const details = v.object({
    kind: v.picklist(["upload", "download"]),
    href: v.nullable(v.string()),
    name: v.nullable(v.string()),
    label: v.string(),
    native: v.boolean(),
});

/** Track user-activated upload controls and actual same-site download links on the selected page.
 * @param grant - Fixed host-owned site and file-transfer ceiling.
 * @returns A sampler that creates a target only after a trusted click during human control.
 */
export function browserFileGestures(grant: BrowserGrant) {
    let armed:
        | {
              cdp: CDPSession;
              doc: Doc;
              epoch: string;
              context: number;
              dispose: () => void;
          }
        | undefined;
    let response: { url: string; name: string | null; time: number } | undefined;
    let chooser: { node: number; time: number } | undefined;
    const disarm = async () => {
        const old = armed;
        armed = undefined;
        response = undefined;
        chooser = undefined;
        old?.dispose();
        if (old)
            await old.cdp
                .send("Runtime.callFunctionOn", {
                    executionContextId: old.context,
                    functionDeclaration: sample,
                    arguments: [{ value: null }],
                    returnByValue: true,
                })
                .catch(() => {});
    };
    return async (cdp: CDPSession | undefined, doc: Doc | null, epoch: string | null) => {
        if (
            armed &&
            (armed.cdp !== cdp ||
                armed.epoch !== epoch ||
                doc?.loader !== armed.doc.loader ||
                doc?.url !== armed.doc.url)
        )
            await disarm();
        if (
            !epoch ||
            !cdp ||
            !doc ||
            grant.mode !== "control" ||
            (!grant.uploads && !grant.downloads)
        )
            return null;
        if (!armed) {
            const { executionContextId } = await cdp.send("Page.createIsolatedWorld", {
                frameId: doc.id,
                worldName: "mira-operator-file-controls",
            });
            const onDownload = (e: {
                frameId: string;
                url: string;
                suggestedFilename: string;
            }) => {
                if (doc.id === e.frameId)
                    response = {
                        url: e.url,
                        name: e.suggestedFilename,
                        time: Date.now(),
                    };
            };
            const onChooser = (e: { frameId: string; backendNodeId?: number }) => {
                if (doc.id === e.frameId && e.backendNodeId && grant.uploads)
                    chooser = { node: e.backendNodeId, time: Date.now() };
            };
            await cdp.send("Page.enable");
            cdp.on("Page.downloadWillBegin", onDownload);
            cdp.on("Page.fileChooserOpened", onChooser);
            armed = {
                cdp,
                doc,
                epoch,
                context: executionContextId,
                dispose: () => {
                    cdp.off("Page.downloadWillBegin", onDownload);
                    cdp.off("Page.fileChooserOpened", onChooser);
                },
            };
        }
        const signal = response && Date.now() - response.time < 6000 ? response : null;
        const clickedChooser = chooser;
        chooser = undefined;
        const chosen =
            clickedChooser && Date.now() - clickedChooser.time < 1800
                ? await cdp
                      .send("DOM.resolveNode", {
                          backendNodeId: clickedChooser.node,
                          executionContextId: armed.context,
                      })
                      .catch(() => null)
                : null;
        const group = "mira-clicked-file";
        try {
            const { result, exceptionDetails } = await cdp.send(
                "Runtime.callFunctionOn",
                {
                    executionContextId: armed.context,
                    objectGroup: group,
                    functionDeclaration: sample,
                    arguments: [
                        { value: epoch },
                        { value: Boolean(grant.uploads) },
                        { value: Boolean(grant.downloads) },
                        { value: signal?.url ?? null },
                        { value: signal?.name ?? null },
                        { value: signal?.time ?? null },
                        chosen?.object.objectId
                            ? { objectId: chosen.object.objectId }
                            : { value: null },
                        { value: clickedChooser?.time ?? null },
                    ],
                }
            );
            if (exceptionDetails || !result.objectId) return null;
            const objectId = result.objectId;
            const info = await cdp.send("Runtime.callFunctionOn", {
                objectId,
                functionDeclaration:
                    "function(){return {kind:this.kind, href:this.href, name:this.name, label:this.label, native:this.native};}",
                returnByValue: true,
            });
            const data = v.parse(details, info.result.value);
            if (data.href && new URL(data.href).origin !== new URL(doc.url).origin)
                return null;
            const element = await cdp.send("Runtime.callFunctionOn", {
                objectId,
                objectGroup: group,
                functionDeclaration: "function(){return this.element;}",
            });
            if (!element.result.objectId) return null;
            const { node } = await cdp.send("DOM.describeNode", {
                objectId: element.result.objectId,
            });
            const end = await publicDocument(cdp, grant.origins);
            if (end.loader !== doc.loader || end.url !== doc.url) return null;
            response = undefined;
            const rawName =
                data.name || (data.href && new URL(data.href).pathname.split("/").pop());
            const name =
                rawName
                    ?.split(/[\\/]/u)
                    .pop()
                    ?.replaceAll(/\p{Cc}/gu, "")
                    .trim()
                    .slice(0, 200)
                    .toWellFormed() || null;
            return { ...data, name, node: node.backendNodeId };
        } finally {
            if (chosen?.object.objectId)
                await cdp
                    .send("Runtime.releaseObject", { objectId: chosen.object.objectId })
                    .catch(() => {});
            await cdp
                .send("Runtime.releaseObjectGroup", { objectGroup: group })
                .catch(() => {});
        }
    };
}
