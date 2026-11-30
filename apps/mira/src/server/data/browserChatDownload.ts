import type { SQL } from "bun";

import type { BrowserCommand } from "../browsing/command";
import type { BrowserDownloadFile } from "../browsing/downloadTransfer";
import {
    type BrowserCommandClaim,
    browserHostContext,
    finishMiraBrowserCommand,
} from "./browserCommands";
import { linkBrowserAttachment } from "./browserFileAttachments";
import { MiraFailure } from "./context";
import { saveMiraFile } from "./files";

/** Publish a same-site document only when the file, active run, original permission and receipt all commit. */
export async function saveBrowserChatDownload(
    client: SQL,
    claim: BrowserCommandClaim,
    id: string,
    operation: Extract<BrowserCommand, { method: "save_attachment" }>,
    directory: string | undefined,
    file: BrowserDownloadFile,
    signal: AbortSignal
) {
    signal.throwIfAborted();
    if (new Bun.CryptoHasher("sha256").update(file.bytes).digest("hex") !== file.sha256)
        throw new Error("The downloaded document changed.");
    const { context } = await client.begin((query) =>
        browserHostContext(client, query, claim)
    );
    await saveMiraFile(
        { client, owner: context.owner, actor: context.actor, run: context.run! },
        directory,
        { id, name: operation.name, bytes: file.bytes },
        async (query, record) => {
            signal.throwIfAborted();
            const attachment = {
                id: record.id,
                name: record.name,
                mediaType: record.mediaType,
                bytes: record.bytes,
            };
            if (
                !(await finishMiraBrowserCommand(
                    client,
                    claim,
                    id,
                    { attachment },
                    { query, origin: operation.origin, approval: operation.approval }
                ))
            )
                throw new MiraFailure(
                    "CONFLICT",
                    "The chat download lost its browser or run authorization."
                );
            await linkBrowserAttachment(query, context.owner, context.run!.id, id);
            signal.throwIfAborted();
        }
    );
}
