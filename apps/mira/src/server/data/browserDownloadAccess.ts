import {
    type miraBrowserHumanOperationSchema,
    unrestrictedBrowserSites,
} from "@homelab/contracts/miraBrowser";
import type { TransactionSQL } from "bun";
import type * as v from "valibot";

import { readBrowserAccess } from "./browserAccess";
import { type MiraContext, MiraFailure } from "./context";

/** Resolve the one site the operator selected for this manual run.
 * @returns The origin and its current permission revision.
 */
export async function approvedChatDownload(context: MiraContext) {
    if (!context.run || context.actor !== `mira:${context.run.id}`)
        throw new MiraFailure(
            "FORBIDDEN",
            "Browser downloads require an active manual chat."
        );
    const [row] = await context.client<
        { origin: string; approval: string }[]
    >`SELECT g.download_origin AS origin,g.download_approval AS approval FROM mira_browser_access g JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner WHERE g.owner=${context.owner} AND g.run_id=${context.run.id} AND g.run_lease=${context.run.leaseToken} AND g.state='active' AND g.mode='control' AND g.download_origin IS NOT NULL AND g.download_approval IS NOT NULL AND r.manual AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=g.run_lease AND r.lease_expires_at>clock_timestamp()`;
    if (!row)
        throw new MiraFailure(
            "PRECONDITION_FAILED",
            "Ask the operator to allow chat attachments from this website in the browser menu, then observe the visible link again."
        );
    return row;
}

type Operation = v.InferOutput<typeof miraBrowserHumanOperationSchema>;

/**
 * Recheck the human's confirmed download source without granting model file-transfer authority.
 * @param query - Transaction holding the owning account's control lock.
 * @param owner - Account bound by the endpoint or trusted host claim.
 * @param id - Exact active browser grant.
 * @param operation - Parsed operator command with the confirmed display filename and origin.
 * @returns Completion only while the same control grant is available.
 */
export async function requireBrowserDownload(
    query: TransactionSQL,
    owner: string,
    id: string,
    operation: Operation
): Promise<void> {
    if (operation.method !== "download")
        throw new Error("Expected a confirmed download.");
    const access = await readBrowserAccess(query, owner, id);
    if (
        !access?.available ||
        access.state !== "active" ||
        access.controller !== "human" ||
        access.mode !== "control" ||
        access.policy?.origins.length !== 1 ||
        (!unrestrictedBrowserSites(access.policy.origins) &&
            access.policy.origins[0] !== operation.origin)
    )
        throw new MiraFailure(
            "FORBIDDEN",
            "The confirmed download website is no longer available."
        );
}
