import { releasePublicationState } from "@homelab/contracts/deployment";
import {
    type MiraComputerUpdateReceipt,
    miraComputerUpdateSchema,
} from "@homelab/contracts/miraComputerUpdates";
import { requireComputerDevice } from "@homelab/mira/data/computerAuthority";
import type { SQL } from "bun";
import * as v from "valibot";

import { releaseSnapshot } from "../integrations/releases/snapshot";

/**
 * Read existing release evidence under the paired device's authorization fence without issuing control access.
 * @param client - Operations database, never the identity database.
 * @param repository - Deployment-configured source shared with the release worker.
 * @param token - Computer-only credential; pairing tickets and browser identities are not accepted.
 * @param reportPublication - Whether the client can display a release that is not ready for download.
 * @returns Bounded-lived installer evidence, or a passive publication status when available.
 */
export async function computerUpdate(
    client: SQL,
    repository: string | undefined,
    token: string,
    reportPublication = false
): Promise<MiraComputerUpdateReceipt> {
    return await client.begin(async (query) => {
        await requireComputerDevice(query, token);
        const snapshot = await releaseSnapshot(query, repository);
        if (!snapshot?.fresh) return { update: null };
        const validForMs = Math.min(
            300_000,
            Date.parse(snapshot.capturedAt) + 20 * 60_000 - Date.now()
        );
        if (!(validForMs > 0)) return { update: null };
        const release = snapshot.value;
        const candidate = release.verified ? release.computer : null;
        if (candidate) {
            const parsed = v.safeParse(miraComputerUpdateSchema, {
                repository,
                version: candidate.version,
                revision: candidate.revision,
                size: candidate.size,
                sha256: candidate.sha256,
                validForMs,
            });
            if (parsed.success) return { update: parsed.output };
        }
        if (
            !reportPublication ||
            !v.is(miraComputerUpdateSchema.entries.version, release.version)
        )
            return { update: null };
        const state = releasePublicationState(release);
        return {
            update: null,
            version: release.version,
            status: state === "verified" ? "unverified" : state,
        };
    });
}
