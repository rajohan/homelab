import { createHash } from "node:crypto";

import * as v from "valibot";

import { computerOrigin } from "./companion";
import { readComputerCredential } from "./credentials";

const enrollment = v.strictObject({
    id: v.pipe(v.string(), v.uuid()),
    credential: v.string(),
    expiresAt: v.pipe(v.string(), v.isoTimestamp()),
    controlAllowed: v.literal(false),
});

/**
 * Read the pairing for the local Windows SDK worker.
 * @param origin - HTTPS origin selected by the computer owner.
 * @returns The device credential issued for this origin.
 */
export async function readLocalDeviceCredential(origin: string): Promise<string> {
    const name = createHash("sha256").update(computerOrigin(origin)).digest("hex");
    const bytes = await Bun.secrets.get({
        service: "no.rajohan.homelab.mira.computer",
        name,
    });
    if (!bytes || bytes.length > 1024) throw new Error("Invalid local pairing.");
    const record = v.parse(enrollment, JSON.parse(bytes));
    if (readComputerCredential(record.credential, "device")?.id !== record.id)
        throw new Error("Invalid local pairing.");
    return record.credential;
}
