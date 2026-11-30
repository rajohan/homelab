import { miraBrowserHumanOperationSchema } from "@homelab/contracts/miraBrowser";
import type { SQL, TransactionSQL } from "bun";
import * as v from "valibot";

import type { BrowserDownloadDelivery } from "../browsing/browserDownloadDelivery";
import type { BrowserDownloadFile } from "../browsing/downloadTransfer";
import { type BrowserCommandClaim, browserHostContext } from "./browserCommands";
import { requireBrowserDownload } from "./browserDownloadAccess";
import { linkBrowserAttachment } from "./browserFileAttachments";
import { auditMira, type MiraContext, MiraFailure } from "./context";
import { saveMiraFile } from "./files";

function requireSignal(signal: AbortSignal): void {
    if (signal.aborted)
        throw new MiraFailure(
            "CONFLICT",
            "The browser download was cancelled before it could be saved."
        );
}

type Operation = v.InferOutput<typeof miraBrowserHumanOperationSchema>;

/**
 * Import a completed download and settle its operator command in the same readiness transaction.
 * @param client - Trusted host database connection.
 * @param claim - Exact durable process/controller identity; never browser parameters.
 * @param command - Once-claimed human command and generation.
 * @param directory - Private product file store, mounted only into the trusted host.
 * @param file - Bounded, digest-verified bytes from the private worker transport.
 * @param signal - Command/run cancellation, checked at reservation and readiness boundaries.
 * @param delivery - Pending direct responses for operators saving a file to their own device.
 * @returns The chat attachment, or completion once the device-only transfer is ready.
 */
export async function saveBrowserDownload(
    client: SQL,
    claim: BrowserCommandClaim,
    command: { id: string; epoch: string; operation: Operation },
    directory: string | undefined,
    file: BrowserDownloadFile,
    signal: AbortSignal,
    delivery?: BrowserDownloadDelivery
) {
    requireSignal(signal);
    const settle = async (query: TransactionSQL, accessId: string) => {
        requireSignal(signal);
        const rows = await query<{ id: string }[]>`
            UPDATE mira_browser_consoles SET state='idle',method=NULL,expires_at=NULL,payload=NULL
            WHERE access_id=${accessId} AND controller='human' AND epoch=${command.epoch}
            AND command_id=${command.id} AND state='claimed' AND method='download' AND expires_at>clock_timestamp()
            RETURNING access_id AS id`;
        if (rows.length !== 1)
            throw new MiraFailure("CONFLICT", "The browser download expired.");
    };
    const operation = v.parse(miraBrowserHumanOperationSchema, command.operation);
    if (
        operation.method !== "download" ||
        new Bun.CryptoHasher("sha256").update(file.bytes).digest("hex") !== file.sha256
    )
        throw new Error("The confirmed browser download is unavailable.");
    const bind = async (query: TransactionSQL) => {
        requireSignal(signal);
        const binding = await browserHostContext(client, query, claim);
        await requireBrowserDownload(
            query,
            binding.context.owner,
            binding.accessId,
            operation
        );
        const [active] = await query<{ id: string }[]>`
            SELECT access_id AS id FROM mira_browser_consoles WHERE access_id=${binding.accessId}
            AND controller='human' AND epoch=${command.epoch} AND command_id=${command.id}
            AND method='download' AND state='claimed' AND expires_at>clock_timestamp() FOR UPDATE`;
        if (!active)
            throw new MiraFailure(
                "CONFLICT",
                "The browser download command expired or changed."
            );
        return binding;
    };
    const initial = await client.begin(bind);
    if (operation.destination === "device") {
        await client.begin(async (query) => {
            const current = await bind(query);
            await auditMira(
                query,
                current.context,
                "file.browser_download_to_device",
                command.id
            );
            await settle(query, current.accessId);
        });
        delivery?.deliver(
            command.id,
            claim.id,
            initial.accessId,
            command.epoch,
            file.bytes
        );
        return;
    }
    const context: MiraContext = {
        client,
        owner: initial.context.owner,
        actor: `human:${initial.context.owner}`,
    };
    requireSignal(signal);
    return saveMiraFile(
        context,
        directory,
        { id: command.id, name: operation.name, bytes: file.bytes },
        async (query) => {
            const current = await bind(query);
            if (
                current.context.owner !== context.owner ||
                current.access.conversationId !== initial.access.conversationId
            )
                throw new Error("The browser download owner changed.");
            await auditMira(query, context, "file.browser_downloaded", command.id);
            await linkBrowserAttachment(
                query,
                context.owner,
                current.access.retained ? null : current.access.runId,
                command.id,
                current.access.conversationId
            );
            await settle(query, current.accessId);
        }
    );
}
